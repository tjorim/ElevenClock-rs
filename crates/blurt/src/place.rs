//! Where new windows go.

/// Top edge for a window of height `h` that would like to be at `top`, moved clear of the bar where the
/// screen has room. Ranges are (top, bottom).
pub fn clear_of(top: i32, h: i32, bar: (i32, i32), area: (i32, i32), gap: i32) -> i32 {
    if top >= bar.1 || top + h <= bar.0 {
        return top;
    }
    let (below, above) = (bar.1 + gap, bar.0 - gap - h);
    if below + h <= area.1 {
        below
    } else if above >= area.0 {
        above
    } else {
        top
    }
}

/// A length on a screen with scaling `from`, for one with `to`. Rounded, so that going back and forth changes nothing.
pub fn rescale(length: i32, from: u32, to: u32) -> i32 {
    let (from, to) = (from.max(1) as i64, to.max(1) as i64);
    ((length as i64 * to + from / 2) / from) as i32
}

/// Where a window goes that was `at` left, top, width and height, so that all of it is in `area`: left, top,
/// right and bottom. The screen can have become smaller since.
pub fn within(at: [i32; 4], area: [i32; 4]) -> [i32; 4] {
    let [x, y, w, h] = at;
    let (w, h) = (w.min(area[2] - area[0]), h.min(area[3] - area[1]));
    [
        x.clamp(area[0], area[2] - w),
        y.clamp(area[1], area[3] - h),
        w,
        h,
    ]
}

#[cfg(test)]
mod tests {
    use super::{clear_of, rescale, within};
    #[test]
    fn windows_open_clear_of_the_bar() {
        let area = (0, 900);
        assert_eq!(clear_of(300, 400, (100, 130), area, 8), 300);
        assert_eq!(clear_of(230, 440, (225, 256), area, 8), 264);
        assert_eq!(clear_of(230, 440, (600, 630), area, 8), 152);
        // No room on either side: stay put rather than leave the screen.
        assert_eq!(clear_of(100, 700, (430, 460), area, 8), 100);
    }
    #[test]
    fn a_width_comes_back_the_same() {
        assert_eq!((rescale(420, 96, 144), rescale(630, 144, 96)), (630, 420));
        for to in [120, 144, 168, 192, 240] {
            for width in 120..900 {
                assert_eq!(rescale(rescale(width, 96, to), to, 96), width)
            }
        }
    }
    #[test]
    fn a_remembered_window_is_all_on_the_screen() {
        let area = [-1920, 0, 0, 1040];
        assert_eq!(within([-1000, 50, 620, 480], area), [-1000, 50, 620, 480]);
        assert_eq!(within([-300, 900, 620, 480], area), [-620, 560, 620, 480]);
        assert_eq!(
            within([-2000, -20, 3000, 1200], area),
            [-1920, 0, 1920, 1040]
        );
    }
}
