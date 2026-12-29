//! How house walls meet. Joins are worked out from where the walls are,
//! never stored, so they can't go stale.
//!
//! Around each spot where walls end, the walls are sorted by direction and
//! every wall's face runs to its neighbour's face. That one rule gives mitred
//! corners at any angle, and T-joins: a wall that ends inside another wall's
//! body has that wall on both sides of it, so it stops at its face.

use kurbo::Vec2;

use super::Point;
use crate::model::ObjectId;

/// Wall ends this close (mm) are one corner.
const SAME_END: f64 = 1.0;
/// A corner's point lies at most this many half-thicknesses out; sharper
/// corners get square ends instead of a spike.
const MITRE_CAP: f64 = 10.0;
/// ... and at most this many where walls run nearly straight on, where a
/// change of thickness would otherwise become a long taper.
const STRAIGHT_CAP: f64 = 2.0;

/// A wall as the joins see it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WallLine {
    pub id: ObjectId,
    pub start: Point,
    pub end: Point,
    pub thickness: f64,
}

/// A wall's outline on the plan, with its joins. "Left" is the side reached
/// by turning the wall's direction a quarter turn from x towards y.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WallOutline {
    pub id: ObjectId,
    /// The wall's own ends, on its centreline.
    pub start: Point,
    pub end: Point,
    /// The left face, from the wall's start to its end.
    pub left: [Point; 2],
    /// The right face, from the wall's start to its end.
    pub right: [Point; 2],
    /// Where three or more walls meet, the middle point each end reaches to.
    pub tips: [Option<Point>; 2],
    /// The stretch (mm from the start) where both faces are straight: doors
    /// and windows fit inside it.
    pub run: (f64, f64),
}

impl WallOutline {
    /// The outline as a closed polygon: along the left face, back along the right.
    pub fn polygon(&self) -> Vec<Point> {
        let mut out = vec![self.left[0], self.left[1]];
        out.extend(self.tips[1]);
        out.extend([self.right[1], self.right[0]]);
        out.extend(self.tips[0]);
        out
    }

    /// The part between two distances from the wall's start, cut square
    /// across. Infinite distances keep that end's join.
    pub fn slice(&self, from: f64, to: f64) -> Vec<Point> {
        let v = self.end - self.start;
        let dir = v / v.hypot().max(1e-9);
        let mut poly = self.polygon();
        for (at, sign) in [(from, 1.0), (to, -1.0)] {
            if at.is_infinite() {
                continue;
            }
            let depth = |p: Point| ((p - self.start).dot(dir) - at) * sign;
            let mut kept = Vec::with_capacity(poly.len() + 1);
            for (i, &a) in poly.iter().enumerate() {
                let b = poly[(i + 1) % poly.len()];
                let (da, db) = (depth(a), depth(b));
                if da >= 0.0 {
                    kept.push(a);
                }
                if (da > 0.0 && db < 0.0) || (da < 0.0 && db > 0.0) {
                    kept.push(a + (b - a) * (da / (da - db)));
                }
            }
            poly = kept;
        }
        if poly.len() < 3 { Vec::new() } else { poly }
    }
}

/// A usable wall: finite, with some length.
#[derive(Clone, Copy)]
struct Body {
    wall: usize,
    start: Point,
    dir: Vec2,
    len: f64,
    half: f64,
}

fn quarter(v: Vec2) -> Vec2 {
    Vec2::new(-v.y, v.x)
}

impl Body {
    fn new(wall: usize, w: &WallLine) -> Option<Body> {
        let v = w.end - w.start;
        let len = v.hypot();
        (len.is_finite() && len > 1e-6 && w.thickness.is_finite() && w.thickness > 0.0).then(|| {
            Body {
                wall,
                start: w.start,
                dir: v / len,
                len,
                half: w.thickness / 2.0,
            }
        })
    }

    fn end(&self, end: usize) -> Point {
        self.start + self.dir * if end == 0 { 0.0 } else { self.len }
    }

    /// How far along this wall `p` is, if another wall ending at `p` meets its
    /// body, away from its ends. That wall may stop short by up to `half`, its
    /// own half thickness: such a gap is always meant to be closed.
    fn holds(&self, p: Point, half: f64) -> Option<f64> {
        let v = p - self.start;
        let t = v.dot(self.dir);
        (t > SAME_END
            && t < self.len - SAME_END
            && v.dot(quarter(self.dir)).abs() <= self.half + half + SAME_END)
            .then_some(t)
    }
}

/// A wall leaving a corner.
#[derive(Clone, Copy)]
struct Arm {
    body: usize,
    /// Which end of the wall is here; None for a wall passing through.
    end: Option<usize>,
    at: Point,
    dir: Vec2,
    len: f64,
    half: f64,
}

/// Wall ends in one spot, and the walls passing through it.
struct Corner {
    point: Point,
    /// (body, which end)
    ends: Vec<(usize, usize)>,
    /// (body, how far along it)
    hosts: Vec<(usize, f64)>,
}

/// The one that stands for `i`'s group.
fn root(group: &mut [usize], mut i: usize) -> usize {
    while group[i] != i {
        group[i] = group[group[i]];
        i = group[i];
    }
    i
}

/// Pair up ends that each have no corner yet but miss one another by less
/// than half a wall, nearest first: such a gap is meant to be closed.
/// `ends` are sorted by x.
fn join_near_misses(
    bodies: &[Body],
    ids: &[ObjectId],
    ends: &[(Point, usize, usize)],
    group: &mut [usize],
) {
    let mut size = vec![0; ends.len()];
    for i in 0..ends.len() {
        size[root(group, i)] += 1;
    }
    let mut alone: Vec<bool> = (0..ends.len()).map(|i| size[root(group, i)] == 1).collect();
    // never so far that a short wall's own two ends could be confused
    let reach = |e: usize| {
        let b = &bodies[ends[e].1];
        b.half.min(b.len / 4.0)
    };
    let far = (0..ends.len()).map(reach).fold(0.0, f64::max);
    let mut near = Vec::new();
    for i in (0..ends.len()).filter(|&i| alone[i]) {
        for j in i + 1..ends.len() {
            if ends[j].0.x - ends[i].0.x > far {
                break;
            }
            let d = ends[i].0.distance(ends[j].0);
            if alone[j] && ends[i].1 != ends[j].1 && d <= reach(i).min(reach(j)) {
                let key = |e: usize| (ids[bodies[ends[e].1].wall], ends[e].2);
                near.push((d, key(i).min(key(j)), key(i).max(key(j)), i, j));
            }
        }
    }
    near.sort_by(|a, b| {
        a.0.total_cmp(&b.0)
            .then_with(|| (a.1, a.2).cmp(&(b.1, b.2)))
    });
    for (.., i, j) in near {
        if alone[i] && alone[j] {
            (alone[i], alone[j]) = (false, false);
            group[i] = j;
        }
    }
}

fn corners(bodies: &[Body], ids: &[ObjectId]) -> Vec<Corner> {
    let mut ends: Vec<(Point, usize, usize)> = (0..bodies.len())
        .flat_map(|b| [0, 1].map(|e| (bodies[b].end(e), b, e)))
        .collect();
    ends.sort_by(|a, b| a.0.x.total_cmp(&b.0.x));
    // join up ends that are close, looking only as far as x allows
    let mut group: Vec<usize> = (0..ends.len()).collect();
    for i in 0..ends.len() {
        for j in i + 1..ends.len() {
            if ends[j].0.x - ends[i].0.x > SAME_END {
                break;
            }
            if ends[i].0.distance(ends[j].0) <= SAME_END {
                let (a, b) = (root(&mut group, i), root(&mut group, j));
                group[a] = b;
            }
        }
    }
    join_near_misses(bodies, ids, &ends, &mut group);
    let mut spots: std::collections::BTreeMap<usize, Vec<(usize, usize)>> = Default::default();
    for (i, &(_, body, end)) in ends.iter().enumerate() {
        let r = root(&mut group, i);
        spots.entry(r).or_default().push((body, end));
    }
    spots
        .into_values()
        .map(|mut ends| {
            // the same answer whatever order the walls come in
            ends.sort_by_key(|&(b, e)| (ids[bodies[b].wall], e));
            let point = bodies[ends[0].0].end(ends[0].1);
            let half = ends.iter().map(|e| bodies[e.0].half).fold(0.0, f64::max);
            let hosts = (0..bodies.len())
                .filter(|h| ends.iter().all(|(b, _)| b != h))
                .filter_map(|h| bodies[h].holds(point, half).map(|t| (h, t)))
                .collect();
            Corner { point, ends, hosts }
        })
        .collect()
}

/// Where arm `a`'s face meets the face of `b`, the next arm round: how far
/// along each arm that is. None when they should have square ends there.
fn meet(a: &Arm, b: &Arm) -> Option<(f64, f64)> {
    let cross = a.dir.cross(b.dir);
    if cross.abs() < 1e-9 {
        return None;
    }
    let pa = a.at + quarter(a.dir) * a.half;
    let pb = b.at - quarter(b.dir) * b.half;
    let gap = pb - pa;
    let (s, t) = (gap.cross(b.dir) / cross, gap.cross(a.dir) / cross);
    let half = a.half.max(b.half);
    let cap = if a.dir.dot(b.dir) < -std::f64::consts::FRAC_1_SQRT_2 {
        STRAIGHT_CAP
    } else {
        MITRE_CAP
    };
    let far = (s * s + a.half * a.half).max(t * t + b.half * b.half);
    (far <= (cap * half).powi(2) && s <= a.len && t <= b.len).then_some((s, t))
}

/// The outline of every wall, in the order given.
pub fn wall_outlines(walls: &[WallLine]) -> Vec<WallOutline> {
    let ids: Vec<ObjectId> = walls.iter().map(|w| w.id).collect();
    let bodies: Vec<Body> = (0..walls.len())
        .filter_map(|i| Body::new(i, &walls[i]))
        .collect();

    // the arms at each corner, going round
    let spots: Vec<(Point, Vec<Arm>)> = corners(&bodies, &ids)
        .into_iter()
        .map(|c| {
            let ends = c.ends.iter().map(|&(b, e)| {
                let w = &bodies[b];
                Arm {
                    body: b,
                    end: Some(e),
                    at: w.end(e),
                    dir: if e == 0 { w.dir } else { -w.dir },
                    len: w.len,
                    half: w.half,
                }
            });
            let hosts = c.hosts.iter().flat_map(|&(b, t)| {
                let w = &bodies[b];
                [(w.dir, w.len - t), (-w.dir, t)].map(|(dir, len)| Arm {
                    body: b,
                    end: None,
                    at: w.start + w.dir * t,
                    dir,
                    len,
                    half: w.half,
                })
            });
            let mut arms: Vec<Arm> = ends.chain(hosts).collect();
            arms.sort_by(|a, b| {
                (a.dir.atan2().total_cmp(&b.dir.atan2()))
                    .then_with(|| ids[bodies[a.body].wall].cmp(&ids[bodies[b.body].wall]))
                    .then_with(|| a.end.cmp(&b.end))
            });
            (c.point, arms)
        })
        .collect();

    // how far each face's ends are moved along the wall: [side][end], where
    // side 0 is left; and which gap between arms decided it
    let mut square: std::collections::HashSet<(usize, usize)> = Default::default();
    let (mut shift, mut gap_of);
    loop {
        shift = vec![[[0.0f64; 2]; 2]; bodies.len()];
        gap_of = vec![[[None; 2]; 2]; bodies.len()];
        for (c, (_, arms)) in spots.iter().enumerate() {
            for i in 0..arms.len() {
                let (a, b) = (&arms[i], &arms[(i + 1) % arms.len()]);
                let met = (arms.len() > 1 && !square.contains(&(c, i)))
                    .then(|| meet(a, b))
                    .flatten()
                    .unwrap_or((0.0, 0.0));
                // seen from its end, a wall's left and right swap
                if let Some(e) = a.end {
                    shift[a.body][e][e] = met.0;
                    gap_of[a.body][e][e] = Some((c, i));
                }
                if let Some(e) = b.end {
                    shift[b.body][1 - e][e] = met.1;
                    gap_of[b.body][1 - e][e] = Some((c, i));
                }
            }
        }
        // a face turned inside out (a wall shorter than its corners): square
        // those corners off and work it out again
        let before = square.len();
        for (b, w) in bodies.iter().enumerate() {
            for side in 0..2 {
                if shift[b][side][0] + shift[b][side][1] > w.len {
                    square.extend(gap_of[b][side].iter().flatten());
                }
            }
        }
        if square.len() == before {
            break;
        }
    }

    let mut tips = vec![[None; 2]; bodies.len()];
    for (point, arms) in &spots {
        let n = arms.len();
        if n < 3 {
            continue; // two walls share one straight joint
        }
        for (i, a) in arms.iter().enumerate() {
            // between two walls passing through (a T) the end is flat
            let beside_an_end =
                arms[(i + 1) % n].end.is_some() || arms[(i + n - 1) % n].end.is_some();
            if let Some(e) = a.end.filter(|_| beside_an_end) {
                tips[a.body][e] = Some(*point);
            }
        }
    }

    let mut out: Vec<WallOutline> = walls
        .iter()
        .map(|w| WallOutline {
            id: w.id,
            start: w.start,
            end: w.end,
            left: [w.start, w.end],
            right: [w.start, w.end],
            tips: [None; 2],
            run: (0.0, 0.0),
        })
        .collect();
    for (b, w) in bodies.iter().enumerate() {
        let face = |side: usize| {
            let off = quarter(w.dir) * if side == 0 { w.half } else { -w.half };
            let s = shift[b][side];
            [
                w.start + off + w.dir * s[0],
                w.start + off + w.dir * (w.len - s[1]),
            ]
        };
        let inset = |end: usize| shift[b][0][end].max(shift[b][1][end]).max(0.0);
        let (from, to) = (inset(0), w.len - inset(1));
        let o = &mut out[w.wall];
        (o.left, o.right) = (face(0), face(1));
        o.tips = tips[b];
        o.run = if from <= to {
            (from, to)
        } else {
            ((from + to) / 2.0, (from + to) / 2.0)
        };
    }
    out
}

/// The wall ends that meet at each corner: (wall, 0 for its start or 1 for
/// its end). An end on its own is listed too.
pub fn wall_corners(walls: &[WallLine]) -> Vec<Vec<(ObjectId, usize)>> {
    let ids: Vec<ObjectId> = walls.iter().map(|w| w.id).collect();
    let bodies: Vec<Body> = (0..walls.len())
        .filter_map(|i| Body::new(i, &walls[i]))
        .collect();
    corners(&bodies, &ids)
        .into_iter()
        .map(|c| {
            c.ends
                .iter()
                .map(|&(b, e)| (ids[bodies[b].wall], e))
                .collect()
        })
        .collect()
}

/// The wall ends that stop at another wall's body: (wall, 0 for its start or 1
/// for its end, the wall it ends on), sorted.
pub fn wall_tees(walls: &[WallLine]) -> Vec<(ObjectId, usize, ObjectId)> {
    let ids: Vec<ObjectId> = walls.iter().map(|w| w.id).collect();
    let bodies: Vec<Body> = (0..walls.len())
        .filter_map(|i| Body::new(i, &walls[i]))
        .collect();
    let id = |b: usize| ids[bodies[b].wall];
    let mut out: Vec<_> = corners(&bodies, &ids)
        .iter()
        .flat_map(|c| {
            c.ends
                .iter()
                .flat_map(|&(b, e)| c.hosts.iter().map(move |&(h, _)| (b, e, h)))
                .map(|(b, e, h)| (id(b), e, id(h)))
                .collect::<Vec<_>>()
        })
        .collect();
    out.sort();
    out
}

/// The walls joined to `id`, end to end or by a T, however many in between;
/// itself included, sorted. Empty when there's no such wall.
pub fn connected_run(walls: &[WallLine], id: ObjectId) -> Vec<ObjectId> {
    let Some(first) = walls.iter().position(|w| w.id == id) else {
        return Vec::new();
    };
    let ids: Vec<ObjectId> = walls.iter().map(|w| w.id).collect();
    let bodies: Vec<Body> = (0..walls.len())
        .filter_map(|i| Body::new(i, &walls[i]))
        .collect();
    let mut found = vec![false; walls.len()];
    found[first] = true;
    let groups: Vec<Vec<usize>> = corners(&bodies, &ids)
        .iter()
        .map(|c| {
            let ends = c.ends.iter().map(|&(b, _)| b);
            let hosts = c.hosts.iter().map(|&(b, _)| b);
            ends.chain(hosts).map(|b| bodies[b].wall).collect()
        })
        .collect();
    loop {
        let before = found.iter().filter(|f| **f).count();
        for g in &groups {
            if g.iter().any(|&w| found[w]) {
                g.iter().for_each(|&w| found[w] = true);
            }
        }
        if found.iter().filter(|f| **f).count() == before {
            break;
        }
    }
    let mut run: Vec<ObjectId> = (0..walls.len())
        .filter(|&i| found[i])
        .map(|i| ids[i])
        .collect();
    run.sort();
    run
}
