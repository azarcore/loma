//! Simple parts that furniture, windows, doors and sheds are made of:
//! rounded blocks, round posts, sloping panels and glass.

use std::f64::consts::TAU;

use crate::textures::to_linear;
use crate::{MeshData, Rgba, SurfaceKind};

type V = [f64; 3];

/// What a part is made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stuff {
    Fabric,
    Timber,
    Painted,
    Metal,
}

const GLASS: Rgba = [0.75, 0.84, 0.87, 0.24];
/// Anything thinner (metres) is left out.
const THINNEST: f64 = 1e-4;
const SIDES: usize = 24;

pub(crate) fn minus(a: V, b: V) -> V {
    [0, 1, 2].map(|i| a[i] - b[i])
}

pub(crate) fn cross(a: V, b: V) -> V {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub(crate) fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn unit(a: V) -> V {
    let len = dot(a, a).sqrt().max(1e-12);
    a.map(|v| v / len)
}

/// A point of a part, which way the part faces there, and how its texture lies.
#[derive(Clone, Copy)]
struct Corner {
    at: V,
    facing: V,
    /// Metres along the texture, and the way it runs.
    on: [f64; 2],
    along: V,
    /// The way the texture's second number grows.
    across: V,
}

/// Parts standing together at one place, turned as on the plan. Their own
/// measures are metres: x to the right, y up, z to the front.
pub(crate) struct Parts {
    made: Vec<MeshData>,
    at: V,
    sin: f64,
    cos: f64,
    /// So that no two parts show the same piece of their texture.
    count: usize,
}

impl Parts {
    /// `turn` in radians, as on the plan.
    pub fn new(at: V, turn: f64) -> Parts {
        let (sin, cos) = turn.sin_cos();
        Parts {
            made: vec![],
            at,
            sin,
            cos,
            count: 0,
        }
    }

    fn turned(&self, p: V) -> V {
        [
            p[0] * self.cos - p[2] * self.sin,
            p[1],
            p[0] * self.sin + p[2] * self.cos,
        ]
    }

    fn add(
        &mut self,
        kind: SurfaceKind,
        color: Rgba,
        corners: &[Corner],
        triangles: &[[usize; 3]],
    ) {
        let is_glass = kind == SurfaceKind::Glass;
        let found = self.made.iter().position(|m| m.kind == kind);
        let i = found.unwrap_or_else(|| {
            self.made.push(MeshData {
                positions: vec![],
                normals: vec![],
                indices: vec![],
                color: if is_glass { GLASS } else { [1.0; 4] },
                kind,
                paint: vec![],
                lay: vec![],
            });
            self.made.len() - 1
        });
        self.count += 1;
        let shift = [0.37, 0.61].map(|s| (self.count as f64 * s).fract());
        let world: Vec<(V, V)> = (corners.iter())
            .map(|c| {
                let p = self.turned(c.at);
                let at = [0, 1, 2].map(|i| p[i] + self.at[i]);
                (at, self.turned(c.facing))
            })
            .collect();
        let lay: Vec<_> = (corners.iter())
            .map(|c| {
                // pictures count downwards
                let up = dot(cross(c.facing, c.along), c.across);
                let t = self.turned(c.along).map(|v| v as f32);
                let hand = if up > 0.0 { -1.0 } else { 1.0 };
                let on = [0, 1].map(|i| (c.on[i] + shift[i]) as f32);
                (on, [t[0], t[1], t[2], hand])
            })
            .collect();
        let m = &mut self.made[i];
        let base = m.positions.len() as u32;
        m.positions
            .extend(world.iter().map(|c| c.0.map(|v| v as f32)));
        m.normals
            .extend(world.iter().map(|c| c.1.map(|v| v as f32)));
        m.lay.extend(lay);
        if !is_glass {
            let paint = [0, 1, 2].map(|i| to_linear(color[i]));
            m.paint.extend(corners.iter().map(|_| paint));
        }
        for t in triangles {
            let [a, b, c] = t.map(|i| corners[i]);
            let n = cross(minus(b.at, a.at), minus(c.at, a.at));
            let out: f64 = [a, b, c].iter().map(|k| dot(n, k.facing)).sum();
            let [i, j, k] = t.map(|i| base + i as u32);
            m.indices
                .extend(if out < 0.0 { [i, k, j] } else { [i, j, k] });
        }
    }

    /// A box with its edges rounded off by `round`. Wood grain runs along
    /// its longest side.
    pub fn block(&mut self, s: Stuff, c: Rgba, x: [f64; 2], y: [f64; 2], z: [f64; 2], round: f64) {
        let lo = [x, y, z].map(|r| r[0].min(r[1]));
        let hi = [x, y, z].map(|r| r[0].max(r[1]));
        let size = minus(hi, lo);
        let thinnest = size.into_iter().fold(f64::MAX, f64::min);
        if !size.iter().all(|v| v.is_finite()) || thinnest < THINNEST {
            return;
        }
        let r = round.min(thinnest * 0.49);
        let r = if r > THINNEST { r } else { 0.0 };
        let longest = (0..3)
            .reduce(|a, b| if size[b] > size[a] { b } else { a })
            .unwrap_or(0);
        let axis_way = |a: usize| [0, 1, 2].map(|i| if i == a { 1.0 } else { 0.0 });
        // corner `s` (one bit for each axis) as part of the face across `axis`
        let corners: Vec<Corner> = (0..8usize)
            .flat_map(|s| (0..3).map(move |axis| (s, axis)))
            .map(|(s, axis)| {
                let up = |a: usize| s >> a & 1 == 1;
                let at = [0, 1, 2].map(|a| {
                    let inset = if a == axis { 0.0 } else { r };
                    if up(a) { hi[a] - inset } else { lo[a] + inset }
                });
                let along = if axis == longest {
                    (axis + 1) % 3
                } else {
                    longest
                };
                let across = 3 - axis - along;
                Corner {
                    at,
                    facing: axis_way(axis).map(|v| if up(axis) { v } else { -v }),
                    on: [at[along], at[across]],
                    along: axis_way(along),
                    across: axis_way(across),
                }
            })
            .collect();
        let id = |s: usize, axis: usize| s * 3 + axis;
        let mut triangles = vec![];
        for axis in 0..3 {
            let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
            for side in 0..2 {
                let s = |a: usize, b: usize| id(side << axis | a << u | b << v, axis);
                triangles.push([s(0, 0), s(1, 0), s(1, 1)]);
                triangles.push([s(0, 0), s(1, 1), s(0, 1)]);
            }
            if r == 0.0 {
                continue;
            }
            // the edges running along `axis`
            for (a, b) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let s = |k: usize| k << axis | a << u | b << v;
                triangles.push([id(s(0), u), id(s(1), u), id(s(1), v)]);
                triangles.push([id(s(0), u), id(s(1), v), id(s(0), v)]);
            }
        }
        if r > 0.0 {
            triangles.extend((0..8).map(|s| [id(s, 0), id(s, 1), id(s, 2)]));
        }
        self.add(kind(s), c, &corners, &triangles);
    }

    /// An upright round (or oval) post or disc around `at` (x, z).
    pub fn post(&mut self, s: Stuff, c: Rgba, at: [f64; 2], y: [f64; 2], radii: [f64; 2]) {
        let (lo, hi) = (y[0].min(y[1]), y[0].max(y[1]));
        let thinnest = (hi - lo).min(radii[0]).min(radii[1]);
        let sizes = [lo, hi, radii[0], radii[1]];
        if !sizes.iter().all(|v| v.is_finite()) || thinnest < THINNEST {
            return;
        }
        let way = |i: usize| (TAU * i as f64 / SIDES as f64).sin_cos();
        let up = [0.0, 1.0, 0.0];
        let mut corners = vec![];
        let mut triangles = vec![];
        for i in 0..=SIDES {
            let (sin, cos) = way(i % SIDES);
            let facing = unit([cos / radii[0], 0.0, sin / radii[1]]);
            let round = TAU * i as f64 / SIDES as f64 * radii[0].max(radii[1]);
            for h in [lo, hi] {
                corners.push(Corner {
                    at: [at[0] + radii[0] * cos, h, at[1] + radii[1] * sin],
                    facing,
                    on: [h, round],
                    along: up,
                    across: [-sin, 0.0, cos],
                });
            }
            if i < SIDES {
                let a = i * 2;
                triangles.extend([[a, a + 1, a + 3], [a, a + 3, a + 2]]);
            }
        }
        for (h, facing) in [(lo, -1.0), (hi, 1.0)] {
            let first = corners.len();
            for i in 0..SIDES {
                let (sin, cos) = way(i);
                let p = [at[0] + radii[0] * cos, h, at[1] + radii[1] * sin];
                corners.push(Corner {
                    at: p,
                    facing: [0.0, facing, 0.0],
                    on: [p[0], p[2]],
                    along: [1.0, 0.0, 0.0],
                    across: [0.0, 0.0, 1.0],
                });
                if i >= 2 {
                    triangles.push([first, first + i - 1, first + i]);
                }
            }
        }
        self.add(kind(s), c, &corners, &triangles);
    }

    /// Flat corners facing `facing`, the texture running from the first to
    /// the second.
    fn flat(corners: &[V], facing: V) -> Vec<Corner> {
        let along = unit(minus(corners[1], corners[0]));
        let across = cross(facing, along);
        (corners.iter())
            .map(|p| Corner {
                at: *p,
                facing,
                on: [dot(*p, along), dot(*p, across)],
                along,
                across,
            })
            .collect()
    }

    /// A flat panel, perhaps sloping: `top` are the corners of its upper face
    /// in order, and it is `thick` from there straight down.
    pub fn panel(&mut self, s: Stuff, c: Rgba, top: [V; 4], thick: f64) {
        let up = unit(cross(minus(top[1], top[0]), minus(top[3], top[0])));
        let up = if up[1] < 0.0 { up.map(|v| -v) } else { up };
        let under = top.map(|p| [p[0], p[1] - thick, p[2]]);
        let middle: V =
            [0, 1, 2].map(|i| (0..4).map(|k| top[k][i] + under[k][i]).sum::<f64>() / 8.0);
        let mut faces = vec![(top, up), (under, up.map(|v| -v))];
        for i in 0..4 {
            let j = (i + 1) % 4;
            let face = [top[i], top[j], under[j], under[i]];
            let n = unit(cross(minus(top[j], top[i]), [0.0, 1.0, 0.0]));
            let out = dot(n, minus(top[i], middle)) >= 0.0;
            faces.push((face, if out { n } else { n.map(|v| -v) }));
        }
        for (face, n) in faces {
            let corners = Self::flat(&face, n);
            self.add(kind(s), c, &corners, &[[0, 1, 2], [0, 2, 3]]);
        }
    }

    /// A sheet of glass between four corners.
    pub fn glass(&mut self, corners: [V; 4]) {
        let n = cross(minus(corners[1], corners[0]), minus(corners[2], corners[0]));
        if dot(n, n).sqrt() < THINNEST * THINNEST {
            return;
        }
        let corners = Self::flat(&corners, unit(n));
        self.add(SurfaceKind::Glass, GLASS, &corners, &[[0, 1, 2], [0, 2, 3]]);
    }

    /// An upright sheet of glass across the front at `z`.
    pub fn pane(&mut self, x: [f64; 2], y: [f64; 2], z: f64) {
        self.glass([
            [x[0], y[0], z],
            [x[1], y[0], z],
            [x[1], y[1], z],
            [x[0], y[1], z],
        ]);
    }

    /// Three corners of glass, as in the gable of a greenhouse.
    pub fn gable(&mut self, corners: [V; 3]) {
        let n = cross(minus(corners[1], corners[0]), minus(corners[2], corners[0]));
        if dot(n, n).sqrt() < THINNEST * THINNEST {
            return;
        }
        let corners = Self::flat(&corners, unit(n));
        self.add(SurfaceKind::Glass, GLASS, &corners, &[[0, 1, 2]]);
    }

    /// One mesh for each kind of stuff used, and one for glass.
    pub fn finish(self) -> Vec<MeshData> {
        self.made
    }
}

/// Put `more` into the meshes of the same kind in `all`.
pub(crate) fn merge(all: &mut Vec<MeshData>, more: Vec<MeshData>) {
    for m in more {
        let same = (all.iter_mut()).find(|a| {
            a.kind == m.kind
                && a.color == m.color
                && a.paint.is_empty() == m.paint.is_empty()
                && a.lay.is_empty() == m.lay.is_empty()
        });
        let Some(a) = same else {
            all.push(m);
            continue;
        };
        let base = a.positions.len() as u32;
        a.indices.extend(m.indices.iter().map(|i| i + base));
        a.positions.extend(m.positions);
        a.normals.extend(m.normals);
        a.paint.extend(m.paint);
        a.lay.extend(m.lay);
    }
}

fn kind(s: Stuff) -> SurfaceKind {
    match s {
        Stuff::Fabric => SurfaceKind::Fabric,
        Stuff::Timber => SurfaceKind::Timber,
        Stuff::Painted => SurfaceKind::Painted,
        Stuff::Metal => SurfaceKind::Metal,
    }
}

/// Two faces in one plane that look the same way, lie over each other and
/// differ in colour or stuff: they would flicker. Where, and how much (m²).
#[cfg(test)]
pub(crate) fn flicker(meshes: &[MeshData]) -> Option<(V, f64)> {
    let mut faces = vec![];
    for m in meshes.iter().filter(|m| m.kind != SurfaceKind::Glass) {
        for t in m.indices.chunks(3) {
            let at = [t[0], t[1], t[2]].map(|i| m.positions[i as usize].map(f64::from));
            let n = cross(minus(at[1], at[0]), minus(at[2], at[0]));
            if dot(n, n) > 1e-14 {
                let paint = m.paint.get(t[0] as usize).copied();
                faces.push((at, unit(n), (m.kind, m.color, paint)));
            }
        }
    }
    for (i, (a, n, look)) in faces.iter().enumerate() {
        for (b, o, other) in &faces[..i] {
            let apart = b.iter().map(|p| dot(minus(*p, a[0]), *n).abs());
            if look == other || dot(*n, *o) < 0.9999 || apart.fold(0.0, f64::max) > 2e-4 {
                continue;
            }
            // what is left of `b` inside the edges of `a`
            let mut left = b.to_vec();
            for k in 0..3 {
                let inward = cross(*n, minus(a[(k + 1) % 3], a[k]));
                let deep = |p: V| dot(minus(p, a[k]), inward);
                let mut kept = vec![];
                for (j, p) in left.iter().enumerate() {
                    let q = left[(j + 1) % left.len()];
                    let (dp, dq) = (deep(*p), deep(q));
                    if dp >= 0.0 {
                        kept.push(*p);
                    }
                    if (dp > 0.0 && dq < 0.0) || (dp < 0.0 && dq > 0.0) {
                        kept.push([0, 1, 2].map(|i| p[i] + (q[i] - p[i]) * dp / (dp - dq)));
                    }
                }
                left = kept;
            }
            let area: f64 = (2..left.len())
                .map(|k| {
                    dot(
                        cross(minus(left[k - 1], left[0]), minus(left[k], left[0])),
                        *n,
                    )
                })
                .sum::<f64>()
                / 2.0;
            if area > 2e-5 {
                return Some((left[0], area));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Rgba = [1.0, 0.0, 0.0, 1.0];
    const BLUE: Rgba = [0.0, 0.0, 1.0, 1.0];

    fn p64(p: [f32; 3]) -> V {
        p.map(f64::from)
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-4
    }

    /// Bounds, after turning back by `turn`.
    fn bounds(m: &MeshData, turn: f64) -> [(f64, f64); 3] {
        let (s, c) = turn.sin_cos();
        let mut out = [(f64::MAX, f64::MIN); 3];
        for p in &m.positions {
            let p = p64(*p);
            let q = [p[0] * c + p[2] * s, p[1], p[2] * c - p[0] * s];
            for (b, v) in out.iter_mut().zip(q) {
                *b = (b.0.min(v), b.1.max(v));
            }
        }
        out
    }

    #[test]
    fn a_block_fills_its_box() {
        let turn = 30f64.to_radians();
        let mut p = Parts::new([0.0; 3], turn);
        p.block(
            Stuff::Timber,
            RED,
            [-1.0, 1.0],
            [0.0, 0.5],
            [-0.3, 0.3],
            0.05,
        );
        let m = &p.finish()[0];
        let b = bounds(m, turn);
        for (got, want) in b.iter().zip([(-1.0, 1.0), (0.0, 0.5), (-0.3, 0.3)]) {
            assert!(close(got.0, want.0) && close(got.1, want.1), "{b:?}");
        }
        for t in m.indices.chunks(3) {
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| p64(m.positions[i as usize]));
            let n = cross(minus(b, a), minus(c, a));
            assert!(dot(n, minus(a, [0.0, 0.25, 0.0])) > 0.0);
        }
    }

    #[test]
    fn a_block_survives_any_size() {
        let sizes = [0.0, 1e-5, 0.01, 1.0, 50.0];
        for x in sizes {
            for y in sizes {
                for z in sizes {
                    for back in [false, true] {
                        let r = |s: f64| if back { [s, 0.0] } else { [0.0, s] };
                        let mut p = Parts::new([0.0; 3], 0.0);
                        p.block(Stuff::Fabric, RED, r(x), r(y), r(z), 0.05);
                        for m in p.finish() {
                            for (q, size) in bounds(&m, 0.0).iter().zip([x, y, z]) {
                                assert!(q.0 > -1e-5 && q.1 < size + 1e-5, "{q:?} {size}");
                            }
                            for n in &m.normals {
                                let n = p64(*n);
                                assert!((dot(n, n).sqrt() - 1.0).abs() < 1e-3);
                            }
                            assert!(
                                m.lay
                                    .iter()
                                    .all(|(a, b)| { a.iter().chain(b).all(|v| v.is_finite()) })
                            );
                            assert!(m.indices.iter().all(|i| (*i as usize) < m.positions.len()));
                        }
                    }
                }
            }
        }
        let mut p = Parts::new([0.0; 3], 0.0);
        p.block(
            Stuff::Fabric,
            RED,
            [0.0, f64::NAN],
            [0.0, 1.0],
            [0.0, 1.0],
            0.1,
        );
        p.post(Stuff::Fabric, RED, [0.0; 2], [0.0, 1.0], [f64::NAN, 1.0]);
        assert!(p.finish().is_empty());
    }

    #[test]
    fn one_mesh_for_each_stuff() {
        let mut p = Parts::new([0.0; 3], 0.0);
        let r = [0.0, 1.0];
        p.block(Stuff::Timber, RED, r, r, r, 0.0);
        p.block(Stuff::Fabric, RED, r, r, r, 0.0);
        p.block(Stuff::Timber, BLUE, r, r, r, 0.0);
        p.pane(r, r, 2.0);
        let m = p.finish();
        let kinds: Vec<_> = m.iter().map(|m| m.kind).collect();
        use SurfaceKind::*;
        assert_eq!(kinds, [Timber, Fabric, Glass]);
        assert!(m[0].paint.contains(&[1.0, 0.0, 0.0]) && m[0].paint.contains(&[0.0, 0.0, 1.0]));
        for m in &m[..2] {
            assert_eq!(m.paint.len(), m.positions.len());
            assert_eq!(m.lay.len(), m.positions.len());
        }
        assert!(m[2].paint.is_empty() && m[2].indices.len() == 6);
    }

    #[test]
    fn grain_runs_along_a_board() {
        let turn = 45f64.to_radians();
        let mut p = Parts::new([0.0; 3], turn);
        p.block(Stuff::Timber, RED, [0.0, 2.0], [0.0, 0.1], [0.0, 0.1], 0.0);
        let m = &p.finish()[0];
        let board = [turn.cos(), 0.0, turn.sin()];
        let mut seen = 0;
        for (n, (on, t)) in m.normals.iter().zip(&m.lay) {
            if dot(p64(*n), board).abs() < 0.1 {
                seen += 1;
                let t = [t[0], t[1], t[2]].map(f64::from);
                assert!(dot(t, board).abs() > 1f64.to_radians().cos());
                assert!(on[0].is_finite());
            }
        }
        assert_eq!(seen, 16);
    }

    /// The hand of the texture is the one `on_surface` uses, or its bumps
    /// would look like dents.
    #[test]
    fn textures_lie_the_right_way_up() {
        let mut p = Parts::new([0.0; 3], 0.0);
        p.block(Stuff::Timber, RED, [0.0, 2.0], [0.0, 1.0], [0.0, 1.0], 0.0);
        p.post(Stuff::Timber, RED, [0.0; 2], [0.0, 1.0], [1.0; 2]);
        let m = &p.finish()[0];
        for t in m.indices.chunks(3) {
            let i = [t[0], t[1], t[2]].map(|i| i as usize);
            let at = i.map(|i| p64(m.positions[i]));
            let on = i.map(|i| m.lay[i].0.map(f64::from));
            let n = p64(m.normals[i[0]]);
            let t = m.lay[i[0]].1.map(f64::from);
            let along = [t[0], t[1], t[2]];
            let up = cross(n, along).map(|v| v * t[3]);
            for k in 1..3 {
                let step = minus(at[k], at[0]);
                // the second number grows downwards
                let down = on[k][1] - on[0][1];
                assert!(
                    (down + dot(step, up)).abs() < 0.05,
                    "{down} {step:?} {up:?}"
                );
                assert!((on[k][0] - on[0][0] - dot(step, along)).abs() < 0.05);
            }
        }
    }

    #[test]
    fn a_post_is_round() {
        let mut p = Parts::new([0.0; 3], 0.0);
        p.post(Stuff::Metal, RED, [1.0, 2.0], [0.0, 3.0], [0.5, 0.3]);
        let m = &p.finish()[0];
        let b = bounds(m, 0.0);
        for (got, want) in b.iter().zip([(0.5, 1.5), (0.0, 3.0), (1.7, 2.3)]) {
            assert!((got.0 - want.0).abs() < 0.005 && (got.1 - want.1).abs() < 0.005);
        }
        // the sides and both ends
        assert_eq!(m.indices.len() / 3, 24 * 2 + 22 * 2);
    }

    #[test]
    fn a_panel_slopes() {
        let mut p = Parts::new([0.0; 3], 0.0);
        let top = [
            [0.0, 1.0, 0.0],
            [2.0, 1.0, 0.0],
            [2.0, 2.0, 1.0],
            [0.0, 2.0, 1.0],
        ];
        p.panel(Stuff::Painted, RED, top, 0.1);
        let m = &p.finish()[0];
        let b = bounds(m, 0.0);
        assert!(close(b[1].0, 0.9) && close(b[1].1, 2.0), "{b:?}");
        let up = m.normals.iter().filter(|n| n[1] > 0.7).count();
        let down = m.normals.iter().filter(|n| n[1] < -0.7).count();
        assert_eq!((up, down), (4, 4));
    }
}
