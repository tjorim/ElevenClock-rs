//! Shared overlay visibility and taskbar band decisions.
use clock_core::PhysicalRect;

/// Unknown/changed shell state always removes coverage. Fullscreen is evaluated
/// per monitor; partially revealed auto-hide taskbars never get an overlay.
pub fn may_show(
    lease_current: bool,
    taskbar_visible: bool,
    measured: PhysicalRect,
    expected: PhysicalRect,
    monitor: PhysicalRect,
    foreground: Option<PhysicalRect>,
    foreground_is_shell: bool,
) -> bool {
    lease_current
        && taskbar_visible
        && measured == expected
        && monitor.contains(measured)
        && (foreground_is_shell || !foreground.is_some_and(|r| r.contains(monitor)))
}

/// Mirror only the visible taskbar's band. Hidden coverage keeps its band: a
/// hidden window covers nothing, and Windows silently ignores `HWND_TOPMOST`
/// from a background process while the desktop is foreground (#23), so a
/// demoted overlay could not get back above the taskbar. Overlays are created
/// in the taskbar's band instead of being promoted later.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BandAction {
    Preserve,
    PromoteToTaskbar,
    Demote,
}
pub fn band_action(show: bool, taskbar_topmost: bool, overlay_topmost: bool) -> BandAction {
    match (show, taskbar_topmost, overlay_topmost) {
        (true, true, false) => BandAction::PromoteToTaskbar,
        (true, false, true) => BandAction::Demote,
        _ => BandAction::Preserve,
    }
}

/// The width and height, from its top left corner, of the part of a clock window
/// that shows the tooltip: all of it but a covered notification area, which
/// starts at `strip_from` on the screen.
pub fn tooltip_area(bounds: PhysicalRect, strip_from: Option<i32>, vertical: bool) -> (i32, i32) {
    let (width, height) = (bounds.width(), bounds.height());
    match strip_from {
        Some(from) if vertical => (width, (from - bounds.top()).clamp(0, height)),
        Some(from) => ((from - bounds.left()).clamp(0, width), height),
        None => (width, height),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn band_changes_only_while_shown() {
        for taskbar_topmost in [false, true] {
            for overlay_topmost in [false, true] {
                assert_eq!(
                    band_action(false, taskbar_topmost, overlay_topmost),
                    BandAction::Preserve
                );
            }
        }
        assert_eq!(band_action(true, true, false), BandAction::PromoteToTaskbar);
        assert_eq!(band_action(true, true, true), BandAction::Preserve);
        assert_eq!(band_action(true, false, true), BandAction::Demote);
        assert_eq!(band_action(true, false, false), BandAction::Preserve);
    }
    #[test]
    fn the_tooltip_leaves_out_a_covered_notification_area() {
        let bounds = PhysicalRect::new(-200, 1032, 120, 48).unwrap();
        assert_eq!(tooltip_area(bounds, None, false), (120, 48));
        assert_eq!(tooltip_area(bounds, Some(-120), false), (80, 48));
        assert_eq!(tooltip_area(bounds, Some(1070), true), (120, 38));
        assert_eq!(tooltip_area(bounds, Some(-500), false), (0, 48));
    }
    #[test]
    fn hides_on_fullscreen_taskbar_slide_or_lost_lease() {
        let monitor = PhysicalRect::new(-1920, 0, 1920, 1080).unwrap();
        let bar = PhysicalRect::new(-1920, 1032, 1920, 48).unwrap();
        let slide = PhysicalRect::new(-1920, 1078, 1920, 48).unwrap();
        assert!(may_show(true, true, bar, bar, monitor, None, false));
        assert!(!may_show(false, true, bar, bar, monitor, None, false));
        assert!(!may_show(true, false, bar, bar, monitor, None, false));
        assert!(!may_show(true, true, slide, bar, monitor, None, false));
        assert!(!may_show(
            true,
            true,
            bar,
            bar,
            monitor,
            Some(monitor),
            false
        ));
        assert!(may_show(true, true, bar, bar, monitor, Some(monitor), true));
        let other = PhysicalRect::new(0, 0, 1920, 1080).unwrap();
        assert!(may_show(true, true, bar, bar, monitor, Some(other), false));
    }
}
