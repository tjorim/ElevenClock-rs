//! SlickClock's icon: a clock face with a text cursor beside it, drawn here so there is no icon file.

pub const SIZE: usize = 32;

/// Rows from the top, four bytes a pixel: blue, green, red, opacity.
pub fn pixels() -> Vec<u8> {
    const STEPS: usize = 4;
    let mut out = Vec::with_capacity(SIZE * SIZE * 4);
    for y in 0..SIZE {
        for x in 0..SIZE {
            // Average a few points in each pixel for smooth edges.
            let mut sum = [0u32; 3];
            let mut hits = 0;
            for i in 0..STEPS * STEPS {
                let at = |p: usize, i: usize| p as f32 + (i as f32 + 0.5) / STEPS as f32;
                if let Some(c) = colour(at(x, i % STEPS), at(y, i / STEPS)) {
                    hits += 1;
                    for (s, c) in sum.iter_mut().zip(c) {
                        *s += c as u32;
                    }
                }
            }
            out.extend(sum.map(|s| s.checked_div(hits).unwrap_or(0) as u8));
            out.push((hits * 255 / (STEPS * STEPS) as u32) as u8);
        }
    }
    out
}

fn colour(x: f32, y: f32) -> Option<[u8; 3]> {
    const TEAL: [u8; 3] = [0x96, 0x88, 0x0F];
    const WHITE: [u8; 3] = [0xFF, 0xFF, 0xFF];
    const AMBER: [u8; 3] = [0x2B, 0xB0, 0xFF];
    let inside = |l: f32, t: f32, r: f32, b: f32| (l..r).contains(&x) && (t..b).contains(&y);
    if inside(21.0, 25.0, 32.0, 30.0) {
        return Some(AMBER);
    }
    // A gap, so the cursor stands clear of the clock.
    if inside(19.0, 23.0, 32.0, 32.0) {
        return None;
    }
    let far = ((x - 15.0).powi(2) + (y - 15.0).powi(2)).sqrt();
    let hands = inside(13.5, 6.5, 16.5, 16.5) || inside(13.5, 13.5, 22.5, 16.5);
    match far {
        _ if hands => Some(TEAL),
        f if f < 11.0 => Some(WHITE),
        f if f < 15.0 => Some(TEAL),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn has_a_face_a_cursor_and_clear_corners() {
        let p = pixels();
        assert_eq!(p.len(), SIZE * SIZE * 4);
        let at = |x: usize, y: usize| &p[(y * SIZE + x) * 4..][..4];
        assert_eq!(at(0, 0)[3], 0);
        assert_eq!(at(9, 20), [255, 255, 255, 255]);
        assert_eq!(at(26, 27), [0x2B, 0xB0, 0xFF, 255]);
    }
}
