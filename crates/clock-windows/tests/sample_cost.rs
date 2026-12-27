//! What one read of the taskbar's color costs, for the CI evidence. Ignored by
//! default: it times real screen captures.
#![cfg(windows)]
use clock_core::PhysicalRect;
use clock_windows::{
    bindings::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN},
    matching, sampler,
};
use std::time::Instant;

#[test]
#[ignore = "times real screen captures; run with --ignored --nocapture"]
fn cost_of_one_taskbar_color_read() {
    // SAFETY: simple metric queries.
    let (width, height) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    // The free piece beside a clock at the usual place of a 48px taskbar.
    let taskbar = PhysicalRect::new(0, height - 48, width, 48).unwrap();
    let clock = PhysicalRect::new(width - 120, height - 48, 108, 48).unwrap();
    let region = matching::free_regions(taskbar, taskbar, &[clock], None, None, 96)[0];
    let mut times: Vec<_> = (0..200)
        .map(|_| {
            let start = Instant::now();
            let pixels = sampler::capture(region.rect).expect("a screen capture");
            std::hint::black_box(matching::read(&pixels, region, matching::FREE_SHARE));
            let taken = start.elapsed();
            // As far apart as they would not be in the app, but not back to back.
            std::thread::sleep(std::time::Duration::from_millis(20));
            taken
        })
        .collect();
    times.sort_unstable();
    println!(
        "one taskbar color read ({}x{}px, {} times): median {:?}, 95th percentile {:?}, longest {:?}",
        region.rect.width(),
        region.rect.height(),
        times.len(),
        times[times.len() / 2],
        times[times.len() * 95 / 100],
        times[times.len() - 1],
    );
}
