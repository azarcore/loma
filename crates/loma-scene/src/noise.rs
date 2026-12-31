//! Smooth noise for shades and textures.

/// A number 0..1 for a grid point, always the same for the same point.
pub(crate) fn hash(x: i32, y: i32, seed: i32) -> f32 {
    let mut h = x
        .wrapping_mul(374_761_393)
        .wrapping_add(y.wrapping_mul(668_265_263))
        .wrapping_add(seed.wrapping_mul(1_274_126_177)) as u32;
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    h = (h ^ (h >> 16)).wrapping_mul(2_246_822_519);
    ((h ^ (h >> 13)) & 0xffff) as f32 / 65_535.0
}

/// Eases 0..1 so neighbouring cells meet without a crease.
pub(crate) fn ease(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

/// Noise 0..1 at a place measured in grid cells.
pub(crate) fn smooth(x: f64, y: f64, seed: i32) -> f32 {
    let (i, j) = (x.floor(), y.floor());
    let (a, b) = (ease((x - i) as f32), ease((y - j) as f32));
    let at = |dx: i32, dy: i32| hash(i as i32 + dx, j as i32 + dy, seed);
    let top = at(0, 0) + (at(1, 0) - at(0, 0)) * a;
    let low = at(0, 1) + (at(1, 1) - at(0, 1)) * a;
    top + (low - top) * b
}
