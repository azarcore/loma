//! What plants are put together from: leaves, blades, limbs and lumps.

use std::f32::consts::{PI, TAU};
use std::ops::{Add, Mul, Range, Sub};

/// A place or direction: x, y (up), z.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct V(pub f32, pub f32, pub f32);

pub(crate) const UP: V = V(0.0, 1.0, 0.0);

impl Add for V {
    type Output = V;
    fn add(self, o: V) -> V {
        V(self.0 + o.0, self.1 + o.1, self.2 + o.2)
    }
}
impl Sub for V {
    type Output = V;
    fn sub(self, o: V) -> V {
        self + o * -1.0
    }
}
impl Mul<f32> for V {
    type Output = V;
    fn mul(self, k: f32) -> V {
        V(self.0 * k, self.1 * k, self.2 * k)
    }
}

impl V {
    pub fn times(self, o: V) -> V {
        V(self.0 * o.0, self.1 * o.1, self.2 * o.2)
    }
    pub fn dot(self, o: V) -> f32 {
        self.0 * o.0 + self.1 * o.1 + self.2 * o.2
    }
    pub fn cross(self, o: V) -> V {
        V(
            self.1 * o.2 - self.2 * o.1,
            self.2 * o.0 - self.0 * o.2,
            self.0 * o.1 - self.1 * o.0,
        )
    }
    pub fn length(self) -> f32 {
        self.dot(self).sqrt()
    }
    /// One long; up if it has no length.
    pub fn unit(self) -> V {
        let l = self.length();
        if l > 1e-6 { self * (1.0 / l) } else { UP }
    }
    /// Some direction square to this one.
    pub fn aside(self) -> V {
        let other = if self.1.abs() < 0.9 {
            UP
        } else {
            V(1.0, 0.0, 0.0)
        };
        self.cross(other).unit()
    }
    /// Level, `a` radians round.
    pub fn around(a: f32) -> V {
        V(a.cos(), 0.0, a.sin())
    }
    /// The direction for two numbers 0..1, all equally likely.
    pub fn towards(u: f32, v: f32) -> V {
        let y = 2.0 * v - 1.0;
        V::around(u * TAU) * (1.0 - y * y).max(0.0).sqrt() + UP * y
    }
}

/// Numbers that look like chance, the same every time for one seed.
pub(crate) struct Chance(u32);

impl Chance {
    pub fn new(seed: u32) -> Chance {
        Chance(seed.wrapping_mul(2_654_435_761) | 1)
    }
    /// 0..1
    pub fn part(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / 16_777_216.0
    }
    pub fn between(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.part()
    }
    pub fn direction(&mut self) -> V {
        let (u, v) = (self.part(), self.part());
        V::towards(u, v)
    }
}

/// Triangles painted corner by corner. The paint multiplies the colour of
/// what they are drawn with.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlantShape {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub paint: Vec<[f32; 3]>,
    pub indices: Vec<u32>,
}

impl PlantShape {
    pub fn triangles(&self) -> u32 {
        self.indices.len() as u32 / 3
    }
}

#[derive(Default)]
pub(crate) struct Growing {
    pub shape: PlantShape,
    /// Where each leaf's triangles are in the shape's indices.
    pub leaves: Vec<Range<usize>>,
}

impl Growing {
    pub fn corner(&mut self, at: V, facing: V, paint: V) -> u32 {
        let n = facing.unit();
        let s = &mut self.shape;
        s.positions.push([at.0, at.1, at.2]);
        s.normals.push([n.0, n.1, n.2]);
        s.paint
            .push([paint.0, paint.1, paint.2].map(|c| c.clamp(0.1, 1.3)));
        s.positions.len() as u32 - 1
    }

    fn leaf_since(&mut self, start: usize) {
        self.leaves.push(start..self.shape.indices.len());
    }

    /// A pointed leaf from `foot`, lying along `along` with its face to
    /// `face`, lit as if it faced `lit`.
    /// Never below the ground.
    pub fn leaf(&mut self, foot: V, along: V, face: V, wide: f32, lit: V, paint: V) {
        let start = self.shape.indices.len();
        let long = along.length();
        let side = along.cross(face);
        let side = if side.length() > 1e-6 * long {
            side.unit()
        } else {
            along.aside()
        } * (long * wide / 2.0);
        let middle = along * 0.45;
        let lowest = [0.0, along.1, middle.1 + side.1, middle.1 - side.1];
        let lowest = foot.1 + lowest.into_iter().fold(f32::MAX, f32::min);
        let foot = foot - UP * lowest.min(0.0);
        let middle = foot + middle;
        let a = self.corner(foot, lit, paint * 0.8);
        let b = self.corner(middle + side, lit, paint);
        let c = self.corner(foot + along, lit, paint * 1.08);
        let d = self.corner(middle - side, lit, paint * 0.94);
        self.shape.indices.extend([a, b, c, a, c, d]);
        self.leaf_since(start);
    }

    /// `count` leaves around `at`, together about `size` across, facing `face`.
    #[allow(clippy::too_many_arguments)]
    pub fn tuft(
        &mut self,
        r: &mut Chance,
        (at, face, size): (V, V, f32),
        count: usize,
        wide: f32,
        lit: V,
        paint: V,
    ) {
        let f = face.unit();
        let a = f.aside();
        let b = f.cross(a);
        let turn = r.between(0.0, TAU);
        for i in 0..count {
            let t = turn + i as f32 / count as f32 * TAU + r.between(-0.6, 0.6);
            let out = (a * t.cos() + b * t.sin() + f * r.between(-0.2, 0.5)).unit();
            let foot = at + out * size * r.between(-0.1, 0.45) + f * size * r.between(-0.3, 0.3);
            let along = out * (size * r.between(0.36, 0.56));
            let lit = lit + r.direction() * 0.3;
            let paint = paint * r.between(0.85, 1.12);
            self.leaf(foot, along, f + r.direction() * 0.5, wide, lit, paint);
        }
    }

    /// A blade from `foot` to a point `rise` higher and `reach` further out,
    /// bending over. Takes `2 * bends - 1` triangles.
    #[allow(clippy::too_many_arguments)]
    pub fn blade(&mut self, foot: V, rise: f32, reach: V, wide: f32, bends: u32, low: V, high: V) {
        let start = self.shape.indices.len();
        let away = if reach.length() > 1e-4 {
            reach.unit()
        } else {
            V(1.0, 0.0, 0.0)
        };
        let side = away.cross(UP).unit() * (wide / 2.0);
        let lit = UP + away * 0.6;
        let on = |t: f32| foot + UP * (rise * t * (1.35 - 0.35 * t)) + reach * (t * t);
        let mut last = None;
        for k in 0..bends {
            let t = k as f32 / bends as f32;
            let half = side * (1.0 - 0.6 * t * t);
            let paint = low + (high - low) * t;
            let now = (
                self.corner(on(t) - half, lit, paint),
                self.corner(on(t) + half, lit, paint),
            );
            if let Some((a, b)) = last.replace(now) {
                self.shape.indices.extend([a, b, now.1, a, now.1, now.0]);
            }
        }
        if let Some((a, b)) = last {
            let tip = self.corner(on(1.0), lit, high);
            self.shape.indices.extend([a, b, tip]);
        }
        self.leaf_since(start);
    }

    /// A wide leaf, folded along its middle, arching from `foot`. Takes
    /// `4 * bends - 4` triangles.
    pub fn arch(&mut self, foot: V, rise: f32, reach: V, wide: f32, bends: u32, paint: V) {
        let start = self.shape.indices.len();
        let away = reach.unit();
        let side = away.cross(UP).unit();
        let on = |t: f32| {
            foot + UP * (rise * t * (2.0 - t) * (1.15 - 0.3 * t * t)) + reach * t.powf(1.4)
        };
        let first = self.corner(foot, UP, paint * 0.5);
        let mut last = [first; 3];
        for k in 1..bends {
            let t = k as f32 / bends as f32;
            // a stalk at first, then widest past the middle
            let half = wide / 2.0 * (PI * t.powf(1.5)).sin().max(0.12);
            let up = UP * (half * 0.35);
            let shade = paint * (0.6 + 0.45 * t);
            let row = [
                self.corner(
                    on(t) - side * half + up,
                    UP + away * 0.3 + side * 0.4,
                    shade,
                ),
                self.corner(on(t), UP + away * 0.3, shade * 0.86),
                self.corner(
                    on(t) + side * half + up,
                    UP + away * 0.3 - side * 0.4,
                    shade,
                ),
            ];
            for i in 0..2 {
                if k > 1 {
                    self.shape
                        .indices
                        .extend([last[i], last[i + 1], row[i + 1]]);
                }
                self.shape.indices.extend([last[i], row[i + 1], row[i]]);
            }
            last = row;
        }
        let tip = self.corner(on(1.0), UP + away * 0.5, paint);
        for i in 0..2 {
            self.shape.indices.extend([last[i], last[i + 1], tip]);
        }
        self.leaf_since(start);
    }

    /// A rounded lump `size` to each side of `at`: `(around, rows)` faces,
    /// `2 * around * (rows - 1)` triangles.
    pub fn lump(&mut self, at: V, size: V, (around, rows): (u32, u32), paint: V) {
        let turned = V(1.0 / size.0, 1.0 / size.1, 1.0 / size.2);
        let on = |g: &mut Self, i: u32, j: u32| {
            let (a, b) = (i as f32 / around as f32 * TAU, j as f32 / rows as f32 * PI);
            let d = V::around(a) * b.sin() + UP * b.cos();
            let p = at + d.times(size);
            g.corner(V(p.0, p.1.max(0.0), p.2), d.times(turned), paint)
        };
        let top = on(self, 0, 0);
        let mut rings = vec![];
        for j in 1..rows {
            rings.push((0..around).map(|i| on(self, i, j)).collect::<Vec<_>>());
        }
        let bottom = on(self, 0, rows);
        let indices = &mut self.shape.indices;
        let next = |i: usize| (i + 1) % around as usize;
        for pair in rings.windows(2) {
            for i in 0..around as usize {
                let (a, b, c, d) = (pair[0][i], pair[0][next(i)], pair[1][i], pair[1][next(i)]);
                indices.extend([a, b, d, a, d, c]);
            }
        }
        if let (Some(high), Some(low)) = (rings.first(), rings.last()) {
            for i in 0..around as usize {
                indices.extend([top, high[next(i)], high[i]]);
                indices.extend([bottom, low[i], low[next(i)]]);
            }
        }
    }

    /// A branch from `a` to `b`: `2 * sides` triangles.
    pub fn limb(&mut self, (a, thick): (V, f32), (b, thin): (V, f32), sides: u32) {
        let along = (b - a).unit();
        let x = along.aside();
        let z = along.cross(x);
        let mut rings = vec![];
        for i in 0..sides {
            let t = i as f32 / sides as f32 * TAU;
            let out = x * t.cos() + z * t.sin();
            let paint = V(1.0, 1.0, 1.0) * (0.85 + 0.25 * (i % 2) as f32);
            rings.push((
                self.corner(a + out * thick, out, paint),
                self.corner(b + out * thin, out, paint),
            ));
        }
        for (i, (low, high)) in rings.iter().enumerate() {
            let (low2, high2) = rings[(i + 1) % rings.len()];
            self.shape
                .indices
                .extend([*low, *high, high2, *low, high2, low2]);
        }
    }

    /// Make everything this much wider and taller, seen from the foot.
    pub fn stretch(&mut self, by: V) {
        for p in &mut self.shape.positions {
            *p = [p[0] * by.0, p[1] * by.1, p[2] * by.2];
        }
    }
}
