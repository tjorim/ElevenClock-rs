//! How the clock matches the taskbar: where to read its color, what counts as a
//! usable read, what is remembered per taskbar and when to look again.
//!
//! Everything here is portable and tested with injected pixels and times. The
//! screen capture is in [`crate::sampler`]; the runtime decides when to call it.
use crate::{
    render::scale_dip,
    theme::{Rgb, SystemAppearance, TaskbarColors, text_color},
};
use clock_core::{PhysicalRect, TaskbarKey};
use std::{collections::HashMap, time::Duration};

/// How often a visible clock's taskbar is read again. Not every slideshow or
/// wallpaper app announces a change.
pub const CHECK_INTERVAL: Duration = Duration::from_secs(10);
/// How long after an announced change the taskbar is read: the cross-fade is over.
pub const SETTLE: Duration = Duration::from_secs(2);
/// A stream of announcements does not put the read off for longer than this.
pub const SETTLE_CAP: Duration = Duration::from_secs(6);
/// Largest difference per channel between two reads of the same color: the
/// dithering of the taskbar's transparency. Only a larger one repaints.
pub const NOISE: u8 = 3;
/// Largest difference per channel between pixels that count as one color.
const TOLERANCE: u8 = 8;
/// Share of a free piece of taskbar that must be one color, in percent. A wrong
/// color is worse than an old one.
pub const FREE_SHARE: usize = 90;
/// Share needed where the Windows clock's own text is part of the read.
pub const COVERED_SHARE: usize = 50;

// The free piece, in 96-DPI pixels: a low band along the taskbar's inner edge,
// above (or beside) the icons and their hover highlights.
const EDGE_GAP: i32 = 2;
const BAND: i32 = 3;
const LENGTH: i32 = 48;
/// Kept between a free piece and our own windows.
const GAP: i32 = 4;
/// At most this many pieces are read in one check.
const PIECES: usize = 4;

/// One rectangle to capture.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SampleRegion {
    pub rect: PhysicalRect,
    /// Rows at the top that hold the taskbar's edge line, not its background.
    pub skip_rows: usize,
    /// The first row is the taskbar's own 1px line, where the clock's top is.
    pub edge: bool,
}

/// The colors read from one region.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TaskbarSample {
    pub background: Rgb,
    pub edge: Rgb,
}

fn is_vertical(taskbar: PhysicalRect) -> bool {
    taskbar.height() > taskbar.width()
}

fn overlaps(a: PhysicalRect, b: PhysicalRect) -> bool {
    a.left() < b.right() && b.left() < a.right() && a.top() < b.bottom() && b.top() < a.bottom()
}

/// Pieces of empty taskbar beside our own `windows`, best first. `windows` are
/// the overlays of this taskbar, the clock first; `native_clock` stands in when
/// none of them is on the taskbar.
pub fn free_regions(
    taskbar: PhysicalRect,
    monitor: PhysicalRect,
    windows: &[PhysicalRect],
    native_clock: Option<PhysicalRect>,
    show_desktop: Option<PhysicalRect>,
    dpi: u32,
) -> Vec<SampleRegion> {
    let dpi = if dpi == 0 { 96 } else { dpi };
    let px = |dip| scale_dip(dip, dpi).max(1);
    let (edge_gap, band, length, gap) = (px(EDGE_GAP), px(BAND), px(LENGTH), px(GAP));
    let vertical = is_vertical(taskbar);
    let mut anchors: Vec<_> = windows
        .iter()
        .copied()
        .filter(|window| overlaps(*window, taskbar))
        .collect();
    let edge = !vertical && anchors.first().is_some_and(|a| a.top() == taskbar.top());
    if anchors.is_empty() {
        anchors.extend(native_clock);
    }
    let along = |rect: PhysicalRect| {
        if vertical {
            (rect.top(), rect.bottom())
        } else {
            (rect.left(), rect.right())
        }
    };
    let (from, to) = along(taskbar);
    let blocked: Vec<_> = windows
        .iter()
        .copied()
        .chain(show_desktop)
        .filter(|rect| overlaps(*rect, taskbar))
        .map(along)
        .collect();
    // Across the bar: just inside the edge that faces the screen.
    let region = |start: i32| {
        if vertical {
            let right_side = taskbar.left() + taskbar.right() > monitor.left() + monitor.right();
            let left = if right_side {
                taskbar.left() + edge_gap
            } else {
                taskbar.right() - edge_gap - band
            };
            Some(SampleRegion {
                rect: PhysicalRect::new(left, start, band, length).ok()?,
                skip_rows: 0,
                edge: false,
            })
        } else {
            let height = (edge_gap + band).min(taskbar.height());
            Some(SampleRegion {
                rect: PhysicalRect::new(start, taskbar.top(), length, height).ok()?,
                skip_rows: (edge_gap.min(height - 1)) as usize,
                edge,
            })
        }
    };
    let mut starts = Vec::new();
    for anchor in &anchors {
        let (start, end) = along(*anchor);
        for piece in [start - gap - length, end + gap, start - 2 * (gap + length)] {
            let free = piece >= from
                && piece + length <= to
                && blocked
                    .iter()
                    .all(|&(low, high)| piece + length <= low || piece >= high);
            if free && !starts.contains(&piece) {
                starts.push(piece);
            }
        }
    }
    starts.into_iter().take(PIECES).filter_map(region).collect()
}

fn channels_differ(a: Rgb, b: Rgb, by: u8) -> bool {
    a.r.abs_diff(b.r) > by || a.g.abs_diff(b.g) > by || a.b.abs_diff(b.b) > by
}

fn unpack(pixel: u32) -> Rgb {
    Rgb::new((pixel >> 16) as u8, (pixel >> 8) as u8, pixel as u8)
}

/// The color of `pixels` (32-bit B,G,R words): the average of those close to the
/// most frequent one, when they are at least `share` percent. `None` when no
/// color dominates.
fn dominant(pixels: &[u32], share: usize) -> Option<Rgb> {
    let mut counts: HashMap<u32, u32> = HashMap::new();
    let (mut best, mut winner) = (0, 0);
    for &pixel in pixels {
        let word = pixel & 0x00ff_ffff;
        let count = counts.entry(word).or_insert(0);
        *count += 1;
        if *count > best {
            (best, winner) = (*count, word);
        }
    }
    let winner = unpack(winner);
    let (mut matching, mut sum) = (0u64, [0u64; 3]);
    for color in pixels.iter().map(|&pixel| unpack(pixel)) {
        if !channels_differ(color, winner, TOLERANCE) {
            matching += 1;
            for (total, channel) in sum.iter_mut().zip([color.r, color.g, color.b]) {
                *total += u64::from(channel);
            }
        }
    }
    if matching == 0 || matching as usize * 100 < pixels.len() * share {
        return None;
    }
    let mean = |total| ((total + matching / 2) / matching) as u8;
    Some(Rgb::new(mean(sum[0]), mean(sum[1]), mean(sum[2])))
}

/// The colors in the captured `pixels` of `region`, row by row from the top.
pub fn read(pixels: &[u32], region: SampleRegion, share: usize) -> Option<TaskbarSample> {
    let width = usize::try_from(region.rect.width()).ok()?;
    let background = dominant(pixels.get(region.skip_rows * width..)?, share)?;
    let edge = region
        .edge
        .then(|| dominant(pixels.get(..width)?, share))
        .flatten()
        .unwrap_or(background);
    Some(TaskbarSample { background, edge })
}

#[derive(Clone, Copy, Debug)]
struct Bar {
    /// What was read, and the appearance it was read for.
    colors: Option<(SystemAppearance, TaskbarColors)>,
    checked: Duration,
    /// A change was announced since the last read.
    announced: bool,
}

/// What is known about each taskbar's color.
#[derive(Debug, Default)]
pub struct Matching {
    bars: HashMap<TaskbarKey, Bar>,
    /// When the first unread change was announced, and when to read for it.
    settle: Option<(Duration, Duration)>,
}
impl Matching {
    /// A wallpaper, theme, accent or display change: read every taskbar again
    /// once the cross-fade is over.
    pub fn announce(&mut self, now: Duration) {
        let first = self.settle.map_or(now, |(first, _)| first);
        self.settle = Some((first, (now + SETTLE).min(first + SETTLE_CAP)));
        for bar in self.bars.values_mut() {
            bar.announced = true;
        }
    }
    /// When an announced read is due, until it has been taken.
    pub fn wake(&self) -> Option<Duration> {
        self.settle.map(|(_, due)| due)
    }
    /// Every announced read that was due has had its turn.
    pub fn settled(&mut self, now: Duration) {
        if self.wake().is_some_and(|due| due <= now) {
            self.settle = None;
        }
    }
    /// Whether this taskbar should be read now, and if so whether the clock may
    /// hide to do it: for a first read and after an announced change, never for
    /// the regular check.
    pub fn due(&self, key: TaskbarKey, now: Duration) -> Option<bool> {
        let Some(bar) = self.bars.get(&key) else {
            return Some(true);
        };
        if bar.announced {
            return self.wake().is_none_or(|due| due <= now).then_some(true);
        }
        (now.saturating_sub(bar.checked) >= CHECK_INTERVAL).then_some(false)
    }
    /// Remember a read, or that there was nothing usable, which keeps what was
    /// known. True when the clock would look different for it.
    pub fn record(
        &mut self,
        key: TaskbarKey,
        system: SystemAppearance,
        sample: Option<TaskbarSample>,
        now: Duration,
    ) -> bool {
        // A first read during a cross-fade is read again after it.
        let announced = self.wake().is_some_and(|due| due > now);
        let previous = self.bars.get(&key).and_then(|bar| bar.colors);
        let kept = previous
            .filter(|(of, _)| *of == system)
            .map(|(_, colors)| colors);
        let mut changed = false;
        let colors = match sample {
            None => previous,
            Some(sample) => {
                let text = text_color(system, sample.background, kept.map(|c| c.text));
                changed = kept.is_none_or(|old| {
                    text != old.text
                        || channels_differ(old.background, sample.background, NOISE)
                        || channels_differ(old.edge, sample.edge, NOISE)
                });
                // Noise keeps the old color, so that a slow drift adds up.
                let colors = match kept {
                    Some(old) if !changed => old,
                    _ => TaskbarColors {
                        background: sample.background,
                        edge: sample.edge,
                        text,
                    },
                };
                Some((system, colors))
            }
        };
        self.bars.insert(
            key,
            Bar {
                colors,
                checked: now,
                announced,
            },
        );
        changed
    }
    /// The taskbar's colors, if they were read for this appearance.
    pub fn colors(&self, key: TaskbarKey, system: SystemAppearance) -> Option<TaskbarColors> {
        let (of, colors) = self.bars.get(&key)?.colors?;
        (of == system).then_some(colors)
    }
    /// The taskbar is gone.
    pub fn remove(&mut self, key: TaskbarKey) {
        self.bars.remove(&key);
    }
}

#[cfg(test)]
mod tests;
