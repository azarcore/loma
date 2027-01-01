//! Covering a right-angled house with rectangles of roof: the largest first,
//! then what is left, each running away from the one it leans on.

use kurbo::Vec2;

use super::Point;
use super::roofs::{ROOF_SIDE_MAX, ROOF_SIDE_MIN};

/// Corners this nearly in line (mm) are in line.
const SAME: f64 = 1.0;
/// Edges this short (mm) may run any way.
const SHORT: f64 = 50.0;
/// The sine of how far off square (1°) a house may be.
const SQUARE: f64 = 0.017_45;
/// A single slope against a taller part is no deeper than this (mm).
const LEAN_MAX: f64 = 6000.0;
/// The most pieces one house gets.
const PIECES_MAX: usize = 100;

/// A piece to put on a house.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LaidRoof {
    pub center: Point,
    /// Along its ridge.
    pub length: f64,
    pub width: f64,
    pub rotation: f64,
    /// A single slope, falling away from the taller part it stands against.
    pub lean_to: bool,
}

/// Why no roof was laid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoRoof {
    /// Not in a house closed off by walls.
    Outside,
    Covered,
    /// It has corners that aren't right angles.
    NotSquare,
}

pub(crate) fn in_ring(ring: &[Point], p: Point) -> bool {
    let mut inside = false;
    for (i, a) in ring.iter().enumerate() {
        let b = ring[(i + 1) % ring.len()];
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (b.x - a.x) * (p.y - a.y) / (b.y - a.y) {
            inside = !inside;
        }
    }
    inside
}

/// A rectangle in the house's own directions.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Box {
    lo: [f64; 2],
    hi: [f64; 2],
}

impl Box {
    fn size(&self, axis: usize) -> f64 {
        self.hi[axis] - self.lo[axis]
    }

    /// Whether the side of `self` at the `high` or low end of `axis` lies
    /// whole on the facing side of `other`.
    fn leans_on(&self, axis: usize, high: bool, other: &Box) -> bool {
        let gap = if high {
            other.lo[axis] - self.hi[axis]
        } else {
            self.lo[axis] - other.hi[axis]
        };
        let across = 1 - axis;
        gap.abs() <= SAME
            && self.lo[across] >= other.lo[across] - SAME
            && self.hi[across] <= other.hi[across] + SAME
    }
}

/// The lines corners lie on, in order.
fn lines(mut at: Vec<f64>) -> Vec<f64> {
    at.sort_by(f64::total_cmp);
    at.dedup_by(|b, a| *b - *a <= SAME);
    at
}

/// Cells between lines, and which of them are free.
struct Grid {
    at: [Vec<f64>; 2],
    free: Vec<Vec<bool>>,
}

impl Grid {
    /// The largest box of free cells that is big enough for a roof.
    fn largest(&self) -> Option<(Box, [usize; 4])> {
        let [xs, ys] = &self.at;
        let mut best: Option<(f64, Box, [usize; 4])> = None;
        for top in 0..self.free.len() {
            let mut open = self.free[top].clone();
            for end in top..self.free.len() {
                for (o, f) in open.iter_mut().zip(&self.free[end]) {
                    *o &= *f;
                }
                if !open.contains(&true) {
                    break;
                }
                let high = ys[end + 1] - ys[top];
                if !(ROOF_SIDE_MIN..=ROOF_SIDE_MAX).contains(&high) {
                    continue;
                }
                let mut from = None;
                for i in 0..=open.len() {
                    match (from, open.get(i) == Some(&true)) {
                        (None, true) => from = Some(i),
                        (Some(a), false) => {
                            from = None;
                            let wide = xs[i] - xs[a];
                            let size = wide * high;
                            if (ROOF_SIDE_MIN..=ROOF_SIDE_MAX).contains(&wide)
                                && best.as_ref().is_none_or(|b| size > b.0 + 1.0)
                            {
                                let found = Box {
                                    lo: [xs[a], ys[top]],
                                    hi: [xs[i], ys[end + 1]],
                                };
                                best = Some((size, found, [a, i, top, end + 1]));
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        best.map(|b| (b.1, b.2))
    }
}

/// Lay roofs inside `ring`, but not under `above` (what stands on top of it)
/// nor where there is one already.
pub(crate) fn lay(
    ring: &[Point],
    above: &[Vec<Point>],
    there: &[[Point; 4]],
) -> Result<Vec<LaidRoof>, NoRoof> {
    let edges = |r: &[Point]| {
        let n = r.len();
        (0..n).map(|i| r[(i + 1) % n] - r[i]).collect::<Vec<_>>()
    };
    let longest = (edges(ring).into_iter())
        .max_by(|a, b| a.hypot2().total_cmp(&b.hypot2()))
        .filter(|v| v.hypot() > SHORT)
        .ok_or(NoRoof::Outside)?;
    // the house's own directions, turned a quarter at most
    let mut u = longest / longest.hypot();
    for _ in 0..3 {
        if u.x > 0.0 && u.y > -u.x && u.y <= u.x {
            break;
        }
        u = Vec2::new(-u.y, u.x);
    }
    let v = Vec2::new(-u.y, u.x);
    let from = ring[0];
    let local = |p: &Point| [(*p - from).dot(u), (*p - from).dot(v)];

    // only what stands on this house matters
    let above: Vec<&Vec<Point>> = (above.iter())
        .filter(|r| {
            r.iter().any(|p| in_ring(ring, *p))
                || ring.iter().any(|p| in_ring(r, *p))
                || touching(ring, r)
        })
        .collect();
    let crooked = |r: &[Point]| {
        edges(r).iter().any(|e| {
            let off = e.dot(u).abs().min(e.dot(v).abs());
            e.hypot() > SHORT && off > e.hypot() * SQUARE
        })
    };
    if crooked(ring) || above.iter().any(|r| crooked(r)) {
        return Err(NoRoof::NotSquare);
    }

    let corners: Vec<[f64; 2]> = (ring.iter())
        .chain(above.iter().copied().flatten())
        .chain(there.iter().flatten())
        .map(local)
        .collect();
    let at = [0, 1].map(|axis| lines(corners.iter().map(|c| c[axis]).collect()));
    let world = |x: f64, y: f64| from + u * x + v * y;
    let cells = |free: &dyn Fn(Point) -> bool| -> Vec<Vec<bool>> {
        at[1]
            .windows(2)
            .map(|y| {
                (at[0].windows(2))
                    .map(|x| free(world((x[0] + x[1]) / 2.0, (y[0] + y[1]) / 2.0)))
                    .collect()
            })
            .collect()
    };
    let under = |p: Point| above.iter().any(|r| in_ring(r, p));
    let mut grid = Grid {
        free: cells(&|p| in_ring(ring, p) && !under(p) && !there.iter().any(|r| in_ring(r, p))),
        at: at.clone(),
    };
    let taken = cells(&under);

    // what is there already is leaned on like a piece laid here
    let mut boxes: Vec<(Box, Option<usize>)> = there
        .iter()
        .map(|r| {
            let c: Vec<_> = r.iter().map(local).collect();
            let of = |axis: usize, f: fn(f64, f64) -> f64| {
                c[1..].iter().fold(c[0][axis], |m, p| f(m, p[axis]))
            };
            let lo = [0, 1].map(|a| of(a, f64::min));
            let hi = [0, 1].map(|a| of(a, f64::max));
            (Box { lo, hi }, None)
        })
        .collect();
    let mut out = Vec::new();
    while out.len() < PIECES_MAX
        && let Some((found, [x0, x1, y0, y1])) = grid.largest()
    {
        for row in &mut grid.free[y0..y1] {
            row[x0..x1].fill(false);
        }
        // how much of each side stands against a taller part
        let against = |axis: usize, high: bool| -> f64 {
            let span = |axis: usize, i: usize| grid.at[axis][i + 1] - grid.at[axis][i];
            let column = if high { x1 } else { x0.wrapping_sub(1) };
            let row = if high { y1 } else { y0.wrapping_sub(1) };
            if axis == 0 {
                (y0..y1)
                    .filter(|&y| taken[y].get(column) == Some(&true))
                    .map(|y| span(1, y))
                    .sum()
            } else {
                (x0..x1)
                    .filter(|&x| taken.get(row).is_some_and(|r| r[x]))
                    .map(|x| span(0, x))
                    .sum()
            }
        };
        let sides = [(0, false), (0, true), (1, false), (1, true)];
        let wall = (sides.iter())
            .map(|&(axis, high)| (against(axis, high), axis, high))
            .filter(|(long, axis, _)| *long >= found.size(1 - axis) / 2.0 && *long > SAME)
            .max_by(|a, b| a.0.total_cmp(&b.0));
        let on = boxes.iter().find_map(|(b, ridge)| {
            (sides.iter())
                .find(|(axis, high)| found.leans_on(*axis, *high, b))
                .map(|&(axis, high)| (axis, high, *b, *ridge))
        });
        // (the axis its ridge runs along, the side it leans from)
        let (ridge, lean) = match (wall, on) {
            (Some((long, axis, high)), _) => {
                let deep = found.size(axis);
                if deep <= LEAN_MAX && deep <= long {
                    (1 - axis, Some(high))
                } else {
                    (axis, None)
                }
            }
            (None, Some((axis, high, b, ridge))) => {
                // wider than the one it meets, its ridge would be higher
                let along_ridge = ridge == Some(axis);
                if along_ridge || found.size(1 - axis) <= b.size(axis) + SAME {
                    (axis, None)
                } else {
                    (1 - axis, Some(high))
                }
            }
            (None, None) => (usize::from(found.size(1) > found.size(0)), None),
        };
        boxes.push((found, Some(ridge)));
        // a single slope falls away from what it leans on
        let way = match (ridge, lean) {
            (0, Some(true)) => -u,
            (0, _) => u,
            (_, Some(false)) => -v,
            (_, _) => v,
        };
        out.push(LaidRoof {
            center: world(
                (found.lo[0] + found.hi[0]) / 2.0,
                (found.lo[1] + found.hi[1]) / 2.0,
            ),
            length: found.size(ridge),
            width: found.size(1 - ridge),
            rotation: crate::model::normalize_degrees(way.y.atan2(way.x).to_degrees()),
            lean_to: lean.is_some(),
        });
    }
    if out.is_empty() {
        // walls alone are no house
        grid.free = cells(&|p| in_ring(ring, p));
        return Err(match grid.largest() {
            Some(_) => NoRoof::Covered,
            None => NoRoof::Outside,
        });
    }
    Ok(out)
}

/// Whether the boxes round two rings overlap.
fn touching(a: &[Point], b: &[Point]) -> bool {
    let bounds = |r: &[Point]| {
        r.iter().fold(
            [f64::MAX, f64::MAX, f64::MIN, f64::MIN],
            |[l, t, r, b], p| [l.min(p.x), t.min(p.y), r.max(p.x), b.max(p.y)],
        )
    };
    let (a, b) = (bounds(a), bounds(b));
    a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]
}
