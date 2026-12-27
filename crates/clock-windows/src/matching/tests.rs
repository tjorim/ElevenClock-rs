use super::*;
use clock_core::{ShellGeneration, TaskbarId};

fn rect(left: i32, top: i32, width: i32, height: i32) -> PhysicalRect {
    PhysicalRect::new(left, top, width, height).unwrap()
}
fn key(id: u64) -> TaskbarKey {
    TaskbarKey {
        generation: ShellGeneration(0),
        id: TaskbarId(id),
    }
}
fn word(color: Rgb) -> u32 {
    u32::from(color.r) << 16 | u32::from(color.g) << 8 | u32::from(color.b)
}
fn sample(value: u8) -> Option<TaskbarSample> {
    let color = Rgb::new(value, value, value);
    Some(TaskbarSample {
        background: color,
        edge: color,
    })
}
const DARK: SystemAppearance = SystemAppearance::Dark;
const LIGHT: SystemAppearance = SystemAppearance::Light;
const WHITE: Rgb = Rgb::new(255, 255, 255);
const BLACK: Rgb = Rgb::new(0, 0, 0);
fn seconds(value: u64) -> Duration {
    Duration::from_secs(value)
}

fn monitor() -> PhysicalRect {
    rect(0, 0, 1920, 1080)
}
fn taskbar() -> PhysicalRect {
    rect(0, 1032, 1920, 48)
}

#[test]
fn a_free_piece_lies_in_a_low_band_beside_the_clock() {
    let clock = rect(1797, 1032, 106, 48);
    let regions = free_regions(taskbar(), monitor(), &[clock], None, None, 96);
    // Before the clock, after it, and further before.
    assert_eq!(
        regions.iter().map(|r| r.rect).collect::<Vec<_>>(),
        [rect(1745, 1032, 48, 5), rect(1693, 1032, 48, 5),],
        "17px after the clock is too little for a piece"
    );
    assert!(regions.iter().all(|r| r.skip_rows == 2 && r.edge));
}

#[test]
fn free_pieces_avoid_our_windows_show_desktop_and_the_taskbar_ends() {
    // A clock on the left, the Windows clock covered on the right.
    let clock = rect(0, 1032, 100, 48);
    let cover = rect(1797, 1032, 106, 48);
    let show_desktop = rect(1907, 1032, 13, 48);
    let windows = [clock, cover];
    let regions = free_regions(taskbar(), monitor(), &windows, None, Some(show_desktop), 96);
    assert!(!regions.is_empty());
    for region in regions {
        assert!(taskbar().contains(region.rect));
        for other in [clock, cover, show_desktop] {
            assert!(!overlaps(region.rect, other), "{region:?}");
        }
    }
    // A taskbar with nothing free has nothing to read.
    let full = rect(0, 1032, 1920, 48);
    assert!(free_regions(taskbar(), monitor(), &[full], None, None, 96).is_empty());
}

#[test]
fn free_pieces_scale_with_the_display_and_follow_a_side_taskbar() {
    let clock = rect(1650, 1008, 150, 72);
    let bar = rect(0, 1008, 1920, 72);
    let scaled = free_regions(bar, monitor(), &[clock], None, None, 144);
    assert_eq!(scaled[0].rect, rect(1572, 1008, 72, 8));
    assert_eq!(scaled[0].skip_rows, 3);

    for (bar, left) in [
        (rect(0, 0, 60, 1080), 60 - 2 - 3),
        (rect(1860, 0, 60, 1080), 1860 + 2),
    ] {
        let clock = rect(bar.left(), 1000, 60, 60);
        let regions = free_regions(bar, monitor(), &[clock], None, None, 96);
        assert_eq!(regions[0].rect, rect(left, 948, 3, 48));
        assert!(!regions[0].edge && regions[0].skip_rows == 0);
    }
}

#[test]
fn a_clock_off_the_taskbar_reads_beside_the_windows_clocks_place() {
    let floating = rect(1800, 0, 106, 48);
    let native = rect(1800, 1032, 100, 48);
    let regions = free_regions(taskbar(), monitor(), &[floating], Some(native), None, 96);
    assert_eq!(regions[0].rect, rect(1748, 1032, 48, 5));
    assert!(!regions[0].edge, "no window of ours sits on the edge line");
}

#[test]
fn a_read_needs_one_dominant_color_and_averages_its_noise() {
    let region = SampleRegion {
        rect: rect(0, 0, 10, 3),
        skip_rows: 1,
        edge: true,
    };
    let edge = Rgb::new(90, 90, 90);
    let mut pixels = vec![word(edge); 10];
    // Dithering around one color, with a stray alpha byte.
    pixels.extend((0..20u8).map(|i| {
        let color = Rgb::new(40 + i % 3, 50, 60);
        word(color) | 0xff00_0000
    }));
    let read_of = |pixels: &[u32]| read(pixels, region, FREE_SHARE);
    let found = read_of(&pixels).unwrap();
    assert_eq!(found.background, Rgb::new(41, 50, 60));
    assert_eq!(found.edge, edge);

    // Two icon pixels of twenty are still a clean read, three are not.
    let icon = word(Rgb::new(250, 250, 250));
    pixels[10..12].fill(icon);
    assert!(read_of(&pixels).is_some());
    pixels[12] = icon;
    assert_eq!(read_of(&pixels), None);
    assert!(
        read(&pixels, region, COVERED_SHARE).is_some(),
        "the clock's own text is expected in the Windows clock's place"
    );
    // A mixed edge row draws no line.
    pixels[10..13].fill(word(Rgb::new(41, 50, 60)));
    pixels[0..5].fill(icon);
    let found = read_of(&pixels).unwrap();
    assert_eq!(found.edge, found.background);
    assert_eq!(read_of(&[]), None);
}

#[test]
fn each_taskbar_keeps_its_own_color_and_loses_it_with_itself() {
    let mut matching = Matching::default();
    assert!(matching.record(key(1), DARK, sample(20), seconds(0)));
    assert!(matching.record(key(2), DARK, sample(230), seconds(0)));
    let first = matching.colors(key(1), DARK).unwrap();
    let second = matching.colors(key(2), DARK).unwrap();
    assert_eq!((first.background.r, first.text), (20, WHITE));
    assert_eq!((second.background.r, second.text), (230, BLACK));
    matching.remove(key(1));
    assert_eq!(matching.colors(key(1), DARK), None);
    assert_eq!(matching.colors(key(2), DARK), Some(second));
    assert_eq!(matching.due(key(1), seconds(1)), Some(true), "a first read");
}

#[test]
fn only_a_real_change_counts_and_slow_drift_adds_up() {
    let mut matching = Matching::default();
    matching.record(key(1), DARK, sample(40), seconds(0));
    assert!(!matching.record(key(1), DARK, sample(43), seconds(10)));
    assert_eq!(matching.colors(key(1), DARK).unwrap().background.r, 40);
    assert!(matching.record(key(1), DARK, sample(44), seconds(20)));
    assert_eq!(matching.colors(key(1), DARK).unwrap().background.r, 44);
    // Nothing usable keeps the old color.
    assert!(!matching.record(key(1), DARK, None, seconds(30)));
    assert_eq!(matching.colors(key(1), DARK).unwrap().background.r, 44);
    // A color read for another appearance is not used for this one.
    assert_eq!(matching.colors(key(1), LIGHT), None);
    assert!(matching.record(key(1), LIGHT, sample(44), seconds(40)));
}

#[test]
fn the_regular_check_never_hides_and_an_announced_one_waits_for_the_fade() {
    let mut matching = Matching::default();
    assert_eq!(matching.due(key(1), seconds(100)), Some(true));
    // A first read that found nothing is not repeated at every paint.
    matching.record(key(1), DARK, None, seconds(100));
    assert_eq!(matching.due(key(1), seconds(101)), None);
    assert_eq!(matching.due(key(1), seconds(109)), None);
    assert_eq!(matching.due(key(1), seconds(110)), Some(false));

    matching.record(key(1), DARK, sample(30), seconds(110));
    matching.announce(seconds(111));
    assert_eq!(matching.wake(), Some(seconds(113)));
    assert_eq!(matching.due(key(1), seconds(112)), None, "still fading");
    matching.settled(seconds(112));
    assert_eq!(matching.wake(), Some(seconds(113)));
    assert_eq!(matching.due(key(1), seconds(113)), Some(true));
    matching.settled(seconds(113));
    assert_eq!(matching.wake(), None);
    // Not read while hidden: still owed when it shows again.
    assert_eq!(matching.due(key(1), seconds(500)), Some(true));
    matching.record(key(1), DARK, sample(30), seconds(500));
    assert_eq!(matching.due(key(1), seconds(501)), None);

    // A first read during a fade is read once more after it.
    matching.announce(seconds(600));
    matching.record(key(2), DARK, sample(30), seconds(601));
    assert_eq!(matching.due(key(2), seconds(601)), None);
    assert_eq!(matching.due(key(2), seconds(602)), Some(true));
}

#[test]
fn a_stream_of_announcements_does_not_put_the_read_off_for_ever() {
    let mut matching = Matching::default();
    matching.record(key(1), DARK, sample(30), seconds(0));
    for at in 10..20 {
        matching.announce(seconds(at));
    }
    assert_eq!(matching.wake(), Some(seconds(10) + SETTLE_CAP));
}
