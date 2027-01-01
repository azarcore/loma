//! Pictures of grass, soil, stone, wood and water, made in code: a repeating
//! square of colour, and one of bumps for the light to catch.

use crate::noise::{ease, hash};
use crate::{Rgba, SurfaceKind};

/// What a surface is covered with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pattern {
    Turf,
    Soil,
    Gravel,
    /// Square stone slabs, each row shifted by half.
    Slabs,
    /// Square tiles in line, with thin joints.
    Tiles,
    /// Floor boards.
    Boards,
    /// Wood without joints.
    Grain,
    /// Level boards on a shed or fence.
    Cladding,
    /// The stones of a garden wall.
    Blocks,
    Plaster,
    Weave,
    Ripples,
    /// Curved clay tiles in rows, each row over the next.
    RoofTiles,
    Slates,
    /// Sheets of metal with raised seams down the slope.
    Seams,
    Felt,
}

impl Pattern {
    pub const ALL: [Pattern; 16] = [
        Pattern::Turf,
        Pattern::Soil,
        Pattern::Gravel,
        Pattern::Slabs,
        Pattern::Tiles,
        Pattern::Boards,
        Pattern::Grain,
        Pattern::Cladding,
        Pattern::Blocks,
        Pattern::Plaster,
        Pattern::Weave,
        Pattern::Ripples,
        Pattern::RoofTiles,
        Pattern::Slates,
        Pattern::Seams,
        Pattern::Felt,
    ];
}

/// The pattern on a kind of surface, and how many metres one repeat covers.
pub fn pattern(kind: SurfaceKind) -> Option<(Pattern, f32)> {
    Some(match kind {
        SurfaceKind::Lawn => (Pattern::Turf, 2.8),
        SurfaceKind::Ground => (Pattern::Turf, 5.0),
        SurfaceKind::Plot => (Pattern::Turf, 3.0),
        SurfaceKind::Bed => (Pattern::Soil, 1.0),
        SurfaceKind::Paving | SurfaceKind::Area | SurfaceKind::FloorStone => (Pattern::Slabs, 2.4),
        SurfaceKind::FloorTile => (Pattern::Tiles, 2.4),
        SurfaceKind::Gravel => (Pattern::Gravel, 0.8),
        SurfaceKind::Path => (Pattern::Gravel, 0.7),
        SurfaceKind::Floor => (Pattern::Boards, 1.6),
        SurfaceKind::Stairs => (Pattern::Grain, 1.6),
        SurfaceKind::Structure | SurfaceKind::Fence => (Pattern::Cladding, 1.1),
        SurfaceKind::Wall => (Pattern::Blocks, 1.6),
        SurfaceKind::HouseWall => (Pattern::Plaster, 1.5),
        SurfaceKind::FloorCarpet => (Pattern::Weave, 0.5),
        SurfaceKind::Water => (Pattern::Ripples, 2.0),
        SurfaceKind::Timber => (Pattern::Grain, 1.2),
        SurfaceKind::Fabric => (Pattern::Weave, 0.4),
        SurfaceKind::RoofTiles => (Pattern::RoofTiles, 2.4),
        SurfaceKind::Slate => (Pattern::Slates, 2.4),
        SurfaceKind::RoofMetal => (Pattern::Seams, 2.0),
        SurfaceKind::Felt => (Pattern::Felt, 2.0),
        SurfaceKind::Hedge | SurfaceKind::Painted | SurfaceKind::Metal | SurfaceKind::Glass => {
            return None;
        }
    })
}

/// A square picture that repeats, with every smaller size of it down to one
/// pixel, one after another (8-bit red, green, blue, alpha).
#[derive(Clone, Debug, PartialEq)]
pub struct Texture {
    pub size: u32,
    pub levels: u32,
    /// sRGB.
    pub color: Vec<u8>,
    /// Which way the surface faces, as x, y, z around 128.
    pub normal: Vec<u8>,
    /// The average colour, in linear light.
    pub mean: [f32; 3],
}

impl Texture {
    /// What to multiply the picture by so that it is `color` on average
    /// (linear light; may be above 1).
    pub fn tint(&self, color: Rgba) -> [f32; 3] {
        [0, 1, 2].map(|c| to_linear(color[c]) / self.mean[c].max(1e-3))
    }
}

/// Where a point of a surface lies on its texture (metres), and the
/// direction the texture runs there (with its handedness).
pub fn on_surface(position: [f32; 3], normal: [f32; 3]) -> ([f32; 2], [f32; 4]) {
    let [x, y, z] = position;
    let [nx, ny, nz] = normal;
    if ny.abs() > 0.7 {
        // seen from above it runs as the plan does; from below, mirrored back
        return ([x, z], [1.0, 0.0, 0.0, ny.signum()]);
    }
    // level along the wall, and down it
    let len = nx.hypot(nz).max(1e-6);
    let (tx, tz) = (nz / len, -nx / len);
    ([x * tx + z * tz, -y], [tx, 0.0, tz, 1.0])
}

/// One value per pixel of a `size` square.
type Layer = Vec<f32>;

/// Smooth noise 0..1 that repeats: `nx` by `ny` cells across the square.
fn noise(size: usize, nx: usize, ny: usize, seed: i32) -> Layer {
    let cell = |k: usize, n: usize| {
        let at = k as f32 * n as f32 / size as f32;
        (at as usize, ease(at.fract()))
    };
    // a row of grid points, spread over the row's pixels
    let row = |j: usize| -> Layer {
        let at = |i: usize| hash((i % nx) as i32, (j % ny) as i32, seed);
        (0..size)
            .map(|x| {
                let (i, t) = cell(x, nx);
                at(i) + (at(i + 1) - at(i)) * t
            })
            .collect()
    };
    let mut out = Vec::with_capacity(size * size);
    let (mut now, mut above, mut below) = (0, row(0), row(1));
    for y in 0..size {
        let (j, t) = cell(y, ny);
        while now < j {
            now += 1;
            above = std::mem::replace(&mut below, row(now + 1));
        }
        out.extend(above.iter().zip(&below).map(|(a, b)| a + (b - a) * t));
    }
    out
}

/// Noise with finer and fainter noise on it: `n` cells across at first.
fn rough(size: usize, n: usize, octaves: i32, seed: i32) -> Layer {
    let mut sum = vec![0.0; size * size];
    let (mut share, mut total, mut cells) = (1.0, 0.0, n);
    for o in 0..octaves {
        for (s, v) in sum.iter_mut().zip(noise(size, cells, cells, seed + o)) {
            *s += share * v;
        }
        total += share;
        share *= 0.55;
        cells *= 2;
    }
    sum.iter_mut().for_each(|s| *s /= total);
    sum
}

/// The layer without its slow changes: every part as light as the next.
fn even(layer: &Layer, size: usize) -> Layer {
    let wide = (size / 32).max(2);
    let mean = layer.iter().sum::<f32>() / layer.len() as f32;
    // average along one direction, going round at the edges
    let blur = |from: &Layer, step: usize, line: usize| {
        let mut out = vec![0.0; from.len()];
        for l in 0..size {
            let at = |k: usize| l * line + (k % size) * step;
            let start = size - wide / 2;
            let mut sum: f32 = (0..wide).map(|k| from[at(start + k)]).sum();
            for k in 0..size {
                out[at(k)] = sum / wide as f32;
                sum += from[at(start + k + wide)] - from[at(start + k)];
            }
        }
        out
    };
    let slow = blur(&blur(layer, 1, size), size, 1);
    let both = layer.iter().zip(slow);
    both.map(|(v, slow)| v - slow + mean).collect()
}

/// Pebbles, `n` across: how near each pixel is to the edge of its pebble
/// (0 at the edge), how far from its middle, and a number per pebble.
fn pebbles(size: usize, n: i32, seed: i32) -> Vec<(f32, f32, f32)> {
    let middle = |i: i32, j: i32| {
        let (ci, cj) = (i.rem_euclid(n), j.rem_euclid(n));
        let at = |s: i32| 0.15 + 0.7 * hash(ci, cj, seed + s);
        (i as f32 + at(0), j as f32 + at(1), hash(ci, cj, seed + 2))
    };
    let row = n + 2;
    let all: Vec<_> = (0..row * row)
        .map(|k| middle(k % row - 1, k / row - 1))
        .collect();
    let scale = n as f32 / size as f32;
    (0..size * size)
        .map(|k| {
            let (x, y) = ((k % size) as f32 * scale, (k / size) as f32 * scale);
            let (i, j) = (x as i32 + 1, y as i32 + 1);
            let (mut first, mut second, mut id) = (9.0f32, 9.0f32, 0.0);
            for dj in -1..=1 {
                for di in -1..=1 {
                    let (px, py, own) = all[((j + dj) * row + i + di) as usize];
                    let d = (px - x) * (px - x) + (py - y) * (py - y);
                    if d < first {
                        (second, first, id) = (first, d, own);
                    } else if d < second {
                        second = d;
                    }
                }
            }
            let (first, second) = (first.sqrt(), second.sqrt());
            (second - first, first, id)
        })
        .collect()
}

/// Rows of stones: `nx` in a row, `ny` rows, every other row shifted when
/// `shifted`. For each pixel: 1 on a stone and 0 in a joint, and a number per
/// stone. `joint` is half a joint's width, as a share of a row's height.
fn stones(size: usize, nx: usize, ny: usize, shifted: bool, joint: f32) -> Vec<(f32, f32)> {
    let long = ny as f32 / nx as f32;
    (0..size * size)
        .map(|k| {
            let y = (k / size) as f32 * ny as f32 / size as f32;
            let row = y as usize;
            let half = if shifted && row % 2 == 1 { 0.5 } else { 0.0 };
            let x = (k % size) as f32 * nx as f32 / size as f32 + half;
            let (u, v) = (x.fract(), y.fract());
            let edge = (u.min(1.0 - u) * long).min(v.min(1.0 - v));
            let own = hash((x as usize % nx) as i32, row as i32, 7);
            (ease((edge / joint).min(1.0)), own)
        })
        .collect()
}

/// Where a pixel is on its tile or slate: 0..1 across it and down it, and a
/// number per tile.
struct Laid {
    across: f32,
    down: f32,
    own: f32,
}

/// `ny` rows of `nx` tiles, every other row shifted when `shifted`.
fn rows(size: usize, nx: usize, ny: usize, shifted: bool) -> Vec<Laid> {
    (0..size * size)
        .map(|k| {
            let y = (k / size) as f32 * ny as f32 / size as f32;
            let row = y as usize;
            let half = if shifted && row % 2 == 1 { 0.5 } else { 0.0 };
            let x = (k % size) as f32 * nx as f32 / size as f32 + half;
            Laid {
                across: x.fract(),
                down: y.fract(),
                own: hash((x as usize % nx) as i32, row as i32, 9),
            }
        })
        .collect()
}

/// The shade a row casts on the top of the next: `dark` at first, gone after
/// `far`.
fn under(down: f32, far: f32, dark: f32) -> f32 {
    dark + (1.0 - dark) * ease((down / far).min(1.0))
}

/// The grain of wood running from left to right.
fn grain(size: usize) -> Layer {
    let (long, fine) = (noise(size, 5, 110, 60), noise(size, 14, 240, 61));
    long.iter()
        .zip(fine)
        .map(|(a, b)| 0.6 * a + 0.4 * b)
        .collect()
}

/// `n` boards across the square, each with a joint somewhere along it.
/// `gap` is half the gap between boards, as a share of a board's width.
fn boards(size: usize, n: usize, gap: f32) -> Vec<(f32, f32)> {
    (0..size * size)
        .map(|k| {
            let y = (k / size) as f32 * n as f32 / size as f32;
            let row = y as i32;
            let x = ((k % size) as f32 / size as f32 + hash(row, 3, 40)).fract();
            let end = (x.min(1.0 - x) * 400.0).clamp(0.35, 1.0);
            let side = (y.fract().min(1.0 - y.fract()) / gap).min(1.0);
            (side * end, hash(row, 1, 41))
        })
        .collect()
}

fn grey(v: f32) -> [f32; 3] {
    [v; 3]
}

/// Colour (sRGB, 0..1) and height for every pixel, and how deep the bumps are.
fn recipe(p: Pattern, n: usize) -> (Vec<[f32; 3]>, Layer, f32) {
    let wood = |on: &[(f32, f32)], vary: f32, bump: f32| {
        let grain = grain(n);
        let both = on.iter().zip(&grain);
        let color = both.clone().map(|(&(k, own), &g)| {
            let v = (0.72 + vary * (own - 0.5) + 0.34 * (g - 0.35)) * (0.4 + 0.6 * k);
            [v, v * (0.97 + 0.03 * g), v * (0.92 + 0.08 * g)]
        });
        (
            color.collect(),
            both.map(|(b, g)| b.0 + 0.12 * g).collect(),
            bump,
        )
    };
    let stone = |on: &[(f32, f32)], vary: f32, bump: f32| {
        let worn = rough(n, 8, 4, 31);
        let both = on.iter().zip(&worn);
        let color = both.clone().map(|(&(k, own), &w)| {
            grey((0.80 + vary * (own - 0.5) + 0.24 * (w - 0.5)) * (0.55 + 0.45 * k))
        });
        (
            color.collect(),
            both.map(|(s, w)| s.0 * 1.6 + w * 0.35).collect(),
            bump,
        )
    };
    match p {
        Pattern::Turf => {
            let patches = rough(n, 4, 4, 1);
            // single blades, and tufts that still show some way off
            let blades = [
                (300, 190, 0.4),
                (210, 330, 0.25),
                (90, 80, 0.3),
                (44, 50, 0.25),
            ];
            let mut fine = vec![0.0; n * n];
            for (k, (nx, ny, share)) in blades.into_iter().enumerate() {
                let layer = noise(n, nx.min(n / 2), ny.min(n / 2), 10 + k as i32);
                fine.iter_mut()
                    .zip(layer)
                    .for_each(|(f, v)| *f += share * v);
            }
            // from far away lighter and darker patches would show as a grid
            let color = even(&fine, n).into_iter().map(|f| {
                let v = 0.74 + 0.40 * (f - 0.5);
                [v, v, v * 0.92]
            });
            let both = patches.iter().zip(&fine);
            (
                color.collect(),
                both.map(|(b, f)| f + 0.3 * b).collect(),
                1.4,
            )
        }
        Pattern::Soil => {
            let clods = pebbles(n, 40, 3);
            let crumbs = rough(n, 8, 5, 21);
            let height: Layer = (clods.iter().zip(&crumbs))
                .map(|(c, r)| r + 0.5 * (0.5 - c.1).max(0.0))
                .collect();
            let color = clods.iter().zip(&height);
            let color = color.map(|(c, h)| grey(0.42 + 0.5 * h + 0.12 * (c.2 - 0.5)));
            (color.collect(), height, 3.0)
        }
        Pattern::Gravel => {
            let all = pebbles(n, 34, 5);
            let edge = |e: f32| (e * 3.0).min(1.0);
            let color = all.iter().map(|&(e, _, own)| {
                let v = (0.58 + 0.34 * own) * (0.6 + 0.4 * edge(e));
                [v * (0.97 + 0.06 * own), v, v * (1.0 - 0.1 * own)]
            });
            let height = all.iter().map(|&(e, d, _)| edge(e) * (1.0 - 0.7 * d));
            (color.collect(), height.collect(), 2.5)
        }
        Pattern::Slabs => stone(&stones(n, 4, 4, true, 0.02), 0.16, 1.6),
        Pattern::Tiles => stone(&stones(n, 4, 4, false, 0.012), 0.05, 1.0),
        Pattern::Blocks => stone(&stones(n, 4, 8, true, 0.06), 0.25, 1.6),
        Pattern::Boards => wood(&boards(n, 8, 0.02), 0.22, 1.0),
        Pattern::Cladding => wood(&boards(n, 8, 0.07), 0.18, 3.0),
        Pattern::Grain => wood(&vec![(1.0, 0.5); n * n], 0.0, 2.0),
        Pattern::Plaster => {
            let g = rough(n, 12, 4, 70);
            (
                g.iter().map(|v| grey(0.94 + 0.06 * (v - 0.5))).collect(),
                g,
                0.5,
            )
        }
        Pattern::Weave => {
            // 40 threads each way, crossing over and under
            let wave = |k: usize| (k as f32 * 40.0 / n as f32 * std::f32::consts::TAU).sin();
            let uneven = rough(n, 24, 3, 80);
            let over: Layer = (0..n * n)
                .map(|k| 0.5 + 0.5 * wave(k % n) * wave(k / n))
                .collect();
            let color = over.iter().zip(&uneven);
            let color = color.map(|(w, u)| grey(0.78 + 0.14 * w + 0.14 * (u - 0.5)));
            (color.collect(), over, 1.2)
        }
        Pattern::Ripples => (vec![grey(0.95); n * n], rough(n, 5, 3, 90), 1.3),
        // the top of these pictures is up the slope
        Pattern::RoofTiles => {
            let all = rows(n, 8, 8, false);
            let worn = rough(n, 8, 4, 100);
            let both = || all.iter().zip(&worn);
            let color = both().map(|(t, w)| {
                let round = 0.5 - 0.5 * (t.across * std::f32::consts::TAU).cos();
                let v = (0.74 + 0.12 * (t.own - 0.5) + 0.12 * (w - 0.5))
                    * (0.70 + 0.30 * round)
                    * under(t.down, 0.12, 0.55);
                [v, v * (0.97 + 0.05 * t.own), v * (0.93 + 0.1 * t.own)]
            });
            let height = both().map(|(t, w)| {
                let round = 0.5 - 0.5 * (t.across * std::f32::consts::TAU).cos();
                2.6 * round + 0.55 * t.down + 0.2 * w
            });
            (color.collect(), height.collect(), 2.0)
        }
        Pattern::Slates => {
            let all = rows(n, 8, 12, true);
            let worn = rough(n, 8, 5, 110);
            let both = || all.iter().zip(&worn);
            let side = |t: &Laid| (t.across.min(1.0 - t.across) / 0.02).min(1.0);
            let color = both().map(|(t, w)| {
                let v = (0.72 + 0.16 * (t.own - 0.5) + 0.16 * (w - 0.5))
                    * (0.55 + 0.45 * side(t))
                    * under(t.down, 0.14, 0.45);
                [v * (0.98 + 0.05 * t.own), v, v]
            });
            let height = both().map(|(t, w)| 0.5 * t.down + 0.3 * side(t) + 0.35 * w);
            (color.collect(), height.collect(), 1.6)
        }
        Pattern::Seams => {
            let worn = rough(n, 6, 4, 120);
            // four seams, each a narrow ridge
            let ridge = |k: usize| {
                let x = ((k % n) as f32 * 4.0 / n as f32 + 0.5).fract();
                (1.0 - (x - 0.5).abs() / 0.03).max(0.0)
            };
            let color = worn.iter().enumerate();
            let color = color.map(|(k, w)| {
                let x = ((k % n) as f32 * 4.0 / n as f32 + 0.5).fract();
                let shade = 1.0 - 0.35 * (1.0 - (x - 0.56).abs() / 0.04).max(0.0);
                grey((0.84 + 0.1 * (w - 0.5) + 0.1 * ridge(k)) * shade)
            });
            let height = (worn.iter().enumerate()).map(|(k, w)| 3.0 * ridge(k) + 0.1 * w);
            (color.collect(), height.collect(), 1.2)
        }
        Pattern::Felt => {
            let grit = noise(n, n / 2, n / 2, 130);
            let worn = rough(n, 6, 4, 131);
            // two widths, the upper one over the lower
            let lap = |k: usize| ((k / n) as f32 * 2.0 / n as f32).fract();
            let both = || grit.iter().zip(&worn).enumerate();
            let color = both().map(|(k, (g, w))| {
                grey((0.72 + 0.3 * (g - 0.5) + 0.16 * (w - 0.5)) * under(lap(k), 0.02, 0.6))
            });
            let height = both().map(|(k, (g, w))| 0.35 * g + 0.2 * w + 0.5 * lap(k));
            (color.collect(), height.collect(), 1.2)
        }
    }
}

/// Make a pattern's pictures, `size` (a power of two) pixels across.
pub fn texture(p: Pattern, size: u32) -> Texture {
    let n = size as usize;
    let (color, height, bump) = recipe(p, n);
    let color: Vec<[u8; 3]> = color.iter().map(|c| c.map(byte)).collect();
    // bumps are as steep on a small picture as on a large one
    let steep = bump * n as f32 / 512.0;
    let at = |x: usize, y: usize| height[y % n * n + x % n];
    let normal = (0..n * n).map(|k| {
        let (x, y) = (k % n, k / n);
        let dx = (at(x + 1, y) - at(x + n - 1, y)) * steep;
        let dy = (at(x, y + 1) - at(x, y + n - 1)) * steep;
        let long = (dx * dx + dy * dy + 1.0).sqrt();
        [-dx / long, dy / long, 1.0 / long].map(|c| byte(c * 0.5 + 0.5))
    });
    let normal: Vec<[u8; 3]> = normal.collect();
    let light: [f32; 256] = std::array::from_fn(|i| to_linear(i as f32 / 255.0));
    let mut sum = [0.0f64; 3];
    for c in &color {
        (0..3).for_each(|i| sum[i] += f64::from(light[usize::from(c[i])]));
    }
    // smaller sizes mix light, not numbers, so the colour stays the same
    let dark: Vec<u8> = (0..=4095)
        .map(|i| byte(to_srgb(i as f32 / 4095.0)))
        .collect();
    let mix = |q: [[u8; 3]; 4]| {
        [0, 1, 2].map(|i| {
            let sum: f32 = q.iter().map(|c| light[usize::from(c[i])]).sum();
            dark[(sum / 4.0 * 4095.0 + 0.5) as usize]
        })
    };
    let lean = |q: [[u8; 3]; 4]| {
        let sum = [0, 1, 2].map(|i| q.iter().map(|c| f32::from(c[i]) - 127.5).sum::<f32>());
        let long = sum.iter().map(|c| c * c).sum::<f32>().sqrt();
        sum.map(|c| byte(c / long * 0.5 + 0.5))
    };
    Texture {
        size,
        levels: size.ilog2() + 1,
        color: smaller_and_smaller(color, n, mix),
        normal: smaller_and_smaller(normal, n, lean),
        mean: sum.map(|s| (s / (n * n) as f64) as f32),
    }
}

/// The picture, then every half size of it down to one pixel.
fn smaller_and_smaller(
    mut px: Vec<[u8; 3]>,
    mut n: usize,
    mix: impl Fn([[u8; 3]; 4]) -> [u8; 3],
) -> Vec<u8> {
    let mut out = Vec::with_capacity(n * n * 16 / 3 + 4);
    loop {
        out.extend(px.iter().flat_map(|c| [c[0], c[1], c[2], 255]));
        if n == 1 {
            return out;
        }
        let half = n / 2;
        let four = |k: usize| {
            let at = k / half * 2 * n + k % half * 2;
            [px[at], px[at + 1], px[at + n], px[at + n + 1]]
        };
        px = (0..half * half).map(|k| mix(four(k))).collect();
        n = half;
    }
}

fn byte(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

fn to_srgb(c: f32) -> f32 {
    if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

pub(crate) fn to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(size: u32) -> impl Iterator<Item = (Pattern, Texture)> {
        Pattern::ALL.into_iter().map(move |p| (p, texture(p, size)))
    }

    /// Pixel (x, y) of the full-size picture.
    fn px(data: &[u8], size: u32, x: u32, y: u32) -> [f32; 3] {
        let i = ((y * size + x) * 4) as usize;
        [0, 1, 2].map(|c| f32::from(data[i + c]))
    }

    fn step(a: [f32; 3], b: [f32; 3]) -> f32 {
        a.iter().zip(b).map(|(a, b)| (a - b).abs()).sum()
    }

    #[test]
    fn textures_join_without_a_seam() {
        for (p, t) in all(128) {
            let n = t.size;
            for data in [&t.color, &t.normal] {
                // how much a whole line of pixels differs from the next one
                let across = |x: u32| {
                    let at = |x, y| px(data, n, x, y);
                    (0..n)
                        .map(|y| step(at(x, y), at((x + 1) % n, y)))
                        .sum::<f32>()
                };
                let down = |y: u32| {
                    let at = |x, y| px(data, n, x, y);
                    (0..n)
                        .map(|x| step(at(x, y), at(x, (y + 1) % n)))
                        .sum::<f32>()
                };
                let most = |f: &dyn Fn(u32) -> f32| (0..n - 1).map(f).fold(0.0, f32::max);
                assert!(across(n - 1) <= most(&across) * 1.25, "{p:?} left to right");
                assert!(down(n - 1) <= most(&down) * 1.25, "{p:?} top to bottom");
            }
        }
    }

    #[test]
    fn every_level_is_there() {
        for size in [256u32, 512] {
            let t = texture(Pattern::Soil, size);
            assert_eq!(t.size, size);
            let sizes = std::iter::successors(Some(size), |s| (*s > 1).then_some(s / 2));
            assert_eq!(t.levels as usize, sizes.clone().count());
            let want: u32 = sizes.map(|s| s * s * 4).sum();
            assert_eq!(
                (t.color.len(), t.normal.len()),
                (want as usize, want as usize)
            );
        }
    }

    #[test]
    fn a_texture_keeps_the_colour() {
        let colours = [
            [0.40, 0.49, 0.24, 1.0],
            [0.0, 0.0, 0.0, 1.0],
            [1.0, 1.0, 1.0, 1.0],
            [0.78, 0.12, 0.12, 1.0],
            [0.12, 0.24, 0.78, 1.0],
        ];
        for (p, t) in all(128) {
            let n = (t.size * t.size) as usize;
            for want in colours {
                let tint = t.tint(want);
                for c in 0..3 {
                    let seen =
                        |i: usize| to_linear(f32::from(t.color[i * 4 + c]) / 255.0) * tint[c];
                    let average = (0..n).map(seen).sum::<f32>() / n as f32;
                    let want = to_linear(want[c]);
                    assert!(
                        (average - want).abs() <= 0.03 * want,
                        "{p:?} {average} {want}"
                    );
                    // nothing glares
                    let most = (0..n).map(seen).fold(0.0, f32::max);
                    assert!(most <= want * 2.2, "{p:?} {most} {want}");
                }
            }
            // and still the same colour seen from far away
            let last = t.color.len() - 4;
            for c in 0..3 {
                let far = to_linear(f32::from(t.color[last + c]) / 255.0);
                assert!((far / t.mean[c] - 1.0).abs() < 0.05, "{p:?}");
            }
        }
    }

    #[test]
    fn a_texture_has_something_to_see() {
        for (p, t) in all(128) {
            let n = t.size;
            let bright: Vec<f32> = (0..n * n)
                .map(|i| px(&t.color, n, i % n, i / n)[1])
                .collect();
            let mean = bright.iter().sum::<f32>() / bright.len() as f32;
            let spread = bright.iter().map(|b| (b - mean).abs()).sum::<f32>() / bright.len() as f32;
            let flat = matches!(p, Pattern::Plaster | Pattern::Ripples);
            assert!(flat || spread > 2.0, "{p:?} {spread}");
            // and bumps for the light
            let level = |i: &u32| {
                let [x, y, _] = px(&t.normal, n, i % n, i / n);
                (x - 127.5).abs() < 2.0 && (y - 127.5).abs() < 2.0
            };
            let bumpy = n * n - (0..n * n).filter(level).count() as u32;
            assert!(bumpy > n * n / 20, "{p:?} {bumpy}");
        }
    }

    #[test]
    fn turf_has_no_marks_to_repeat() {
        // seen small, where a lawn's repeats lie side by side
        for size in [256, 512] {
            let t = texture(Pattern::Turf, size);
            for (across, allowed) in [(16, 0.04), (32, 0.10)] {
                let steps = (size / across).ilog2();
                let before: u32 = (0..steps).map(|k| (size >> k) * (size >> k) * 4).sum();
                let small = &t.color[before as usize..(before + across * across * 4) as usize];
                for c in 0..3 {
                    let light = |p: &[u8]| to_linear(f32::from(p[c]) / 255.0);
                    let off = small.chunks(4).map(|p| (light(p) / t.mean[c] - 1.0).abs());
                    let most = off.fold(0.0, f32::max);
                    assert!(most <= allowed, "{size} {across} {c}: {most}");
                }
            }
        }
    }

    #[test]
    fn the_same_every_time() {
        assert_eq!(texture(Pattern::Turf, 128), texture(Pattern::Turf, 128));
    }

    #[test]
    fn bumps_point_outwards() {
        for (p, t) in all(128) {
            for n in t.normal.chunks(4) {
                let v = [0, 1, 2].map(|c| f32::from(n[c]) / 127.5 - 1.0);
                let len = v.iter().map(|c| c * c).sum::<f32>().sqrt();
                assert!(v[2] > 0.5 && (len - 1.0).abs() < 0.02, "{p:?} {v:?}");
            }
        }
    }

    #[test]
    fn textures_lie_in_metres_on_every_side() {
        let slant = 30f32.to_radians();
        for n in [
            [0.0, 1.0, 0.0],
            [0.0, -1.0, 0.0],
            [0.0, 0.0, -1.0],
            [1.0, 0.0, 0.0],
            [slant.cos(), 0.0, slant.sin()],
        ] {
            let at = [3.0f32, 1.5, -2.0];
            let (uv, [tx, ty, tz, w]) = on_surface(at, n);
            // two directions along the surface, at right angles
            let t = [tx, ty, tz];
            let b = [
                n[1] * t[2] - n[2] * t[1],
                n[2] * t[0] - n[0] * t[2],
                n[0] * t[1] - n[1] * t[0],
            ];
            let to = |d: [f32; 3]| {
                let moved = on_surface([0, 1, 2].map(|i| at[i] + d[i]), n).0;
                [moved[0] - uv[0], moved[1] - uv[1]]
            };
            let (along, up) = (to(t), to(b.map(|c| c * w)));
            assert!(
                (along[0] - 1.0).abs() < 1e-4 && along[1].abs() < 1e-4,
                "{n:?} {along:?}"
            );
            assert!(
                up[0].abs() < 1e-4 && (up[1] + 1.0).abs() < 1e-4,
                "{n:?} {up:?}"
            );
        }
    }

    #[test]
    #[ignore = "prints how long each takes"]
    fn how_long() {
        for p in Pattern::ALL {
            let t = std::time::Instant::now();
            texture(p, 512);
            println!("{p:?} {:?}", t.elapsed());
        }
    }
}
