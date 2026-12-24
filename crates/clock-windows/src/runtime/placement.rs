//! Where each clock goes, on any taskbar edge and off the taskbar.
//!
//! The rules along the taskbar are written once, for a horizontal bar (top or
//! bottom of the screen). A taskbar on the side of the screen uses the same rules
//! with x and y swapped, so "left" means its top end. Off-taskbar positions are
//! worked out in screen coordinates.
use super::{
    OverlayLayout, Placed, desktop_limits, grow_placement, notification_cover, overlay_layout,
    place_overlay, sits_off_native_clock,
};
use crate::render::scale_dip;
use clock_core::{ClockLocation, PhysicalRect};

/// The placement preferences, with sizes in 96-DPI pixels, and the taskbar's DPI.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ClockPlacement {
    pub dpi: u32,
    pub extra_width_dip: u16,
    pub x_offset_dip: i16,
    pub cover_notifications: bool,
    pub clock_on_left: bool,
    pub cover_windows_clock: bool,
    pub second_clock: bool,
    pub location: ClockLocation,
    pub y_offset_dip: i16,
    pub pin_to_desktop: bool,
}

/// Which windows a clock sits among. A Windows-clock cover or notification
/// strip is always on the taskbar.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Layer {
    /// Over the taskbar, immediately above it.
    #[default]
    Taskbar,
    /// Moved off the taskbar's row, still immediately above the taskbar.
    Floating,
    /// Off the taskbar, behind other windows.
    Desktop,
}

/// Where the visible clocks go, and the extra overlay when no clock is in the
/// Windows clock's place: a Windows-clock cover, a notification-area strip, or
/// both.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OverlayPlacement {
    pub clock: Placed,
    /// The clock at the other end of the taskbar.
    pub second: Option<Placed>,
    pub native_cover: Option<Placed>,
    pub layer: Layer,
    /// The taskbar is on the side of the screen, so strip ranges, text areas and
    /// dividers run from top to bottom.
    pub vertical: bool,
}
impl OverlayPlacement {
    /// One clock over a horizontal taskbar.
    pub fn single(clock: Placed) -> Self {
        Self {
            clock,
            second: None,
            native_cover: None,
            layer: Layer::Taskbar,
            vertical: false,
        }
    }
}

pub fn is_vertical(taskbar: PhysicalRect) -> bool {
    taskbar.height() > taskbar.width()
}

fn transpose(rect: PhysicalRect) -> PhysicalRect {
    PhysicalRect::new(rect.top(), rect.left(), rect.height(), rect.width())
        .expect("swapping the axes keeps a valid rect valid")
}
/// A strip is already a range along the taskbar, so only the bounds turn.
fn transpose_placed((bounds, strip): Placed) -> Placed {
    (transpose(bounds), strip)
}

fn intersects(a: PhysicalRect, b: PhysicalRect) -> bool {
    a.left() < b.right() && b.left() < a.right() && a.top() < b.bottom() && b.top() < a.bottom()
}

fn scaled(dip: i16, dpi: u32) -> i32 {
    scale_dip(i32::from(dip), if dpi == 0 { 96 } else { dpi })
}

/// Placement on a horizontal taskbar, in its row. Replacement always covers the
/// Windows slot. On the left of the taskbar a second overlay covers the Windows
/// clock when covering is turned on; otherwise this is [`place_overlay`].
fn place_along(
    clock: PhysicalRect,
    show_desktop: Option<PhysicalRect>,
    taskbar: PhysicalRect,
    placement: ClockPlacement,
) -> OverlayPlacement {
    if placement.second_clock {
        // One clock in the Windows clock's place and one at the far end.
        let single = ClockPlacement {
            second_clock: false,
            ..placement
        };
        let near = place_along(
            clock,
            show_desktop,
            taskbar,
            ClockPlacement {
                clock_on_left: false,
                ..single
            },
        );
        let far = place_along(
            clock,
            show_desktop,
            taskbar,
            ClockPlacement {
                clock_on_left: true,
                cover_windows_clock: false,
                cover_notifications: false,
                ..single
            },
        );
        let room =
            far.clock.0.width() >= clock.width() && far.clock.0.right() <= near.clock.0.left();
        return OverlayPlacement {
            second: room.then_some(far.clock),
            ..near
        };
    }
    let replacement = place_overlay(
        clock,
        placement.cover_notifications,
        show_desktop,
        taskbar,
        placement.dpi,
        placement.extra_width_dip,
        placement.x_offset_dip,
    );
    if !placement.clock_on_left {
        return OverlayPlacement::single(replacement);
    }
    let clock_cover = grow_placement(clock, false, show_desktop, taskbar);
    let native_cover = native_cover(clock, show_desktop, taskbar, placement);
    let dpi = if placement.dpi == 0 {
        96
    } else {
        placement.dpi
    };
    let extra = scale_dip(i32::from(placement.extra_width_dip), dpi).max(0);
    let offset = scale_dip(i32::from(placement.x_offset_dip), dpi);
    let width = clock.width().saturating_add(extra).max(1);
    let (left_limit, _, _) = desktop_limits(clock, show_desktop, taskbar);
    let right_limit = clock_cover.0.left().min(taskbar.right());
    let mut left = taskbar.left().saturating_add(offset).max(left_limit);
    let mut right = left.saturating_add(width).min(right_limit);
    if right.saturating_sub(left) < clock.width() {
        left = right
            .saturating_sub(width)
            .max(left_limit)
            .max(taskbar.left());
        right = left.saturating_add(width).min(right_limit);
    }
    if right <= left || right > right_limit {
        if placement.cover_windows_clock {
            return OverlayPlacement::single(replacement);
        }
        // Covering is off: keep the Windows clock exposed even when the left
        // interval cannot hold the overlay (mirrored taskbars put the clock
        // immediately after Show Desktop).
        let (_, far_right, _) = desktop_limits(clock, show_desktop, taskbar);
        left = clock_cover
            .0
            .right()
            .max(clock.right())
            .saturating_add(offset)
            .max(clock.right());
        right = left
            .saturating_add(width)
            .min(far_right)
            .min(taskbar.right());
        if right <= left {
            left = clock.right();
            right = far_right.min(taskbar.right()).max(left.saturating_add(1));
        }
    }
    let fallback = if placement.cover_windows_clock {
        replacement.0
    } else {
        PhysicalRect::new(clock.right(), clock.top(), 1, clock.height()).unwrap_or(clock)
    };
    let bounds = PhysicalRect::new(
        left,
        clock.top(),
        right - left,
        clock.bottom() - clock.top(),
    )
    .unwrap_or(fallback);
    OverlayPlacement {
        native_cover,
        ..OverlayPlacement::single((bounds, None))
    }
}

/// What stays over the Windows clock's place when no clock is in it.
fn native_cover(
    clock: PhysicalRect,
    show_desktop: Option<PhysicalRect>,
    taskbar: PhysicalRect,
    placement: ClockPlacement,
) -> Option<Placed> {
    if placement.cover_windows_clock {
        Some(grow_placement(
            clock,
            placement.cover_notifications,
            show_desktop,
            taskbar,
        ))
    } else {
        notification_cover(clock, placement.cover_notifications, show_desktop, taskbar)
    }
}

/// The clocks moved off the taskbar's row, in screen coordinates: `None` when
/// the settings keep them in it. A moved clock stays on its monitor and never
/// covers Show Desktop.
fn off_taskbar(
    clock: PhysicalRect,
    show_desktop: Option<PhysicalRect>,
    taskbar: PhysicalRect,
    monitor: PhysicalRect,
    placement: ClockPlacement,
) -> Option<(Placed, Option<Placed>, Layer)> {
    let vertical = is_vertical(taskbar);
    let y_offset = scaled(placement.y_offset_dip, placement.dpi);
    // The screen edge that holds the taskbar is the taskbar's row.
    let location = match placement.location {
        ClockLocation::ScreenTop if !vertical && taskbar.top() <= monitor.top() => {
            ClockLocation::Taskbar
        }
        ClockLocation::ScreenBottom if !vertical && taskbar.bottom() >= monitor.bottom() => {
            ClockLocation::Taskbar
        }
        other => other,
    };
    // On a side taskbar a vertical offset only slides the clock along the bar.
    if location == ClockLocation::Taskbar && (vertical || y_offset == 0) {
        return None;
    }
    let dpi = if placement.dpi == 0 {
        96
    } else {
        placement.dpi
    };
    let extra = scale_dip(i32::from(placement.extra_width_dip), dpi).max(0);
    let x_offset = scaled(placement.x_offset_dip, placement.dpi);
    let width = clock
        .width()
        .saturating_add(extra)
        .min(monitor.width())
        .max(1);
    let height = clock.height().min(monitor.height()).max(1);
    let y = match location {
        ClockLocation::Taskbar => clock.top(),
        ClockLocation::ScreenTop => monitor.top(),
        ClockLocation::ScreenBottom => monitor.bottom().saturating_sub(height),
    }
    .saturating_add(y_offset);
    let (near, far) = if vertical {
        // Beside the bar, and against the opposite edge of the screen.
        if taskbar.left().saturating_add(taskbar.right())
            > monitor.left().saturating_add(monitor.right())
        {
            (taskbar.left().saturating_sub(width), monitor.left())
        } else {
            (taskbar.right(), monitor.right().saturating_sub(width))
        }
    } else {
        // Where the clock usually is, and the far end.
        let near = clock.right().saturating_sub(width);
        if placement.clock_on_left && !placement.second_clock {
            (taskbar.left(), near)
        } else {
            (near, taskbar.left())
        }
    };
    let at = |x: i32| {
        let inside = |value: i32, low: i32, high: i32| value.min(high).max(low);
        let mut left = inside(
            x.saturating_add(x_offset),
            monitor.left(),
            monitor.right().saturating_sub(width),
        );
        let mut top = inside(y, monitor.top(), monitor.bottom().saturating_sub(height));
        let mut bounds = PhysicalRect::new(left, top, width, height).unwrap_or(clock);
        if let Some(desktop) = show_desktop.filter(|desktop| intersects(*desktop, bounds)) {
            if vertical {
                top = if desktop.top() >= clock.bottom() {
                    desktop.top().saturating_sub(height)
                } else {
                    desktop.bottom()
                };
            } else {
                left = if desktop.left() >= clock.right() {
                    desktop.left().saturating_sub(width)
                } else {
                    desktop.right()
                };
            }
            bounds = PhysicalRect::new(left, top, width, height).unwrap_or(clock);
        }
        bounds
    };
    let main = at(near);
    let second = placement
        .second_clock
        .then(|| at(far))
        .filter(|second| !intersects(*second, main));
    // Behind the taskbar a pinned clock could never be seen.
    let pinned = placement.pin_to_desktop
        && !intersects(main, taskbar)
        && second.is_none_or(|second| !intersects(second, taskbar));
    Some((
        (main, None),
        second.map(|second| (second, None)),
        if pinned {
            Layer::Desktop
        } else {
            Layer::Floating
        },
    ))
}

/// Placement of every window for one taskbar, from its verified clock rect.
pub fn place_clock(
    clock: PhysicalRect,
    show_desktop: Option<PhysicalRect>,
    taskbar: PhysicalRect,
    monitor: PhysicalRect,
    placement: ClockPlacement,
) -> OverlayPlacement {
    let vertical = is_vertical(taskbar);
    let mut placed = if vertical {
        // Both offsets slide the clock along a side taskbar.
        let along = if placement.location == ClockLocation::Taskbar {
            placement
                .x_offset_dip
                .saturating_add(placement.y_offset_dip)
        } else {
            0
        };
        let turned = place_along(
            transpose(clock),
            show_desktop.map(transpose),
            transpose(taskbar),
            ClockPlacement {
                x_offset_dip: along,
                ..placement
            },
        );
        OverlayPlacement {
            clock: transpose_placed(turned.clock),
            second: turned.second.map(transpose_placed),
            native_cover: turned.native_cover.map(transpose_placed),
            vertical: true,
            ..turned
        }
    } else {
        place_along(clock, show_desktop, taskbar, placement)
    };
    if let Some((main, second, layer)) =
        off_taskbar(clock, show_desktop, taskbar, monitor, placement)
    {
        placed.clock = main;
        placed.second = second;
        placed.layer = layer;
        placed.native_cover = if vertical {
            native_cover(
                transpose(clock),
                show_desktop.map(transpose),
                transpose(taskbar),
                placement,
            )
            .map(transpose_placed)
        } else {
            native_cover(clock, show_desktop, taskbar, placement)
        };
    }
    placed
}

/// Where the text of one of the placement's clocks goes, given the Windows
/// clock's rect. `second` picks the clock at the other end of the taskbar.
pub fn content_layout(
    native: PhysicalRect,
    placement: &OverlayPlacement,
    second: bool,
) -> OverlayLayout {
    let placed = match placement.second {
        Some(other) if second => other,
        _ => placement.clock,
    };
    let (native, placed) = if placement.vertical {
        (transpose(native), transpose_placed(placed))
    } else {
        (native, placed)
    };
    // A clock away from the Windows clock's place fills its own window.
    let reference = if placement.layer != Layer::Taskbar || sits_off_native_clock(placed.0, native)
    {
        placed.0
    } else {
        native
    };
    OverlayLayout {
        vertical: placement.vertical,
        off_taskbar: placement.layer != Layer::Taskbar,
        ..overlay_layout(reference, placed)
    }
}
