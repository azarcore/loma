//! The land around the design, out to the horizon.

use kurbo::Rect;

use crate::{MeshBuilder, MeshData, SurfaceKind, natural_color, noise::smooth};

/// The ground lies a little below the plot (metres).
const GROUND_Y: f64 = -0.01;
/// Small squares reach this far beyond the design, so its shade is fine
/// where people look.
const NEAR_M: f64 = 12.0;
/// The ground ends this far beyond the design: past the haze.
const FAR_M: f64 = 1_300.0;
/// The smallest square, and how many of them at most across the near part.
const SQUARE_M: f64 = 2.0;
const NEAR_SQUARES: f64 = 36.0;
/// Each square further out is this much larger than the last.
const GROWTH: f64 = 1.45;

/// How light the ground is at a place (metres): slow changes in three sizes
/// that never line up, so the grass on it doesn't look like wallpaper.
pub(crate) fn shade(x: f64, z: f64) -> f32 {
    let at = |size: f64, seed: i32| smooth(x / size, z / size, seed) - 0.5;
    0.975 + 0.09 * at(7.0, 1) + 0.09 * at(19.0, 2) + 0.07 * at(53.0, 3)
}

/// Where the grid's lines run between `from` and `to`, and on to the horizon.
fn lines(from: f64, to: f64) -> Vec<f64> {
    let (lo, hi) = (from - NEAR_M, to + NEAR_M);
    let n = ((hi - lo) / SQUARE_M).ceil().min(NEAR_SQUARES);
    let square = (hi - lo) / n;
    let mut outwards = vec![];
    let (mut at, mut step) = (0.0, square);
    while at < FAR_M {
        step *= GROWTH;
        at += step;
        outwards.push(at);
    }
    let before = outwards.iter().rev().map(|d| lo - d);
    let near = (0..=n as usize).map(|i| lo + square * i as f64);
    let after = outwards.iter().map(|d| hi + d);
    before.chain(near).chain(after).collect()
}

/// The ground around a design with these bounds (metres).
pub(crate) fn mesh(r: Rect) -> MeshData {
    let (xs, zs) = (lines(r.x0, r.x1), lines(r.y0, r.y1));
    let mut b = MeshBuilder::default();
    let mut paint = Vec::with_capacity(xs.len() * zs.len());
    for &z in &zs {
        for &x in &xs {
            b.positions.push([x as f32, GROUND_Y as f32, z as f32]);
            b.normals.push([0.0, 1.0, 0.0]);
            paint.push([shade(x, z); 3]);
        }
    }
    let row = xs.len() as u32;
    for j in 0..zs.len() as u32 - 1 {
        for i in 0..row - 1 {
            let a = j * row + i;
            b.indices
                .extend([a, a + row, a + 1, a + 1, a + row, a + row + 1]);
        }
    }
    let color = natural_color(SurfaceKind::Ground).unwrap_or([0.5, 0.6, 0.4, 1.0]);
    MeshData {
        paint,
        ..b.finish(SurfaceKind::Ground, color)
    }
}
