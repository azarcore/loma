//! The spaces house walls close off, traced from the walls' own outlines so
//! a room is exactly what is drawn between them.
//!
//! Gaps too narrow to see are filled, the outlines are cut where they meet, the pieces with wall on one side and
//! free space on the other are kept, and following them round gives each
//! space's edge, and the edges of anything standing free inside it.

use std::collections::HashMap;

use kurbo::Vec2;

use super::{Point, WallOutline};

/// Points this close (mm) are one.
const SAME: f64 = 0.1;
/// Gaps between walls up to this wide (mm) are too narrow to see: they count
/// as wall.
const HAIR: f64 = 1.0;
/// How far to each side of a piece to look for wall (mm).
const LOOK: f64 = 0.05;
/// Breaks up to this long (mm) are bridged, should rounding leave any.
const BRIDGE: f64 = 2.0;
/// How far cuts move (mm) to get off an edge they are exactly `SAME` from.
const NUDGES: [Vec2; 4] = [
    Vec2::new(0.03, 0.04),
    Vec2::new(-0.03, -0.04),
    Vec2::new(-0.04, 0.03),
    Vec2::new(0.04, -0.03),
];
/// Edges up to this long (mm) are smoothed away when a cut goes wrong.
const STEPS: [f64; 2] = [0.0, HAIR];
/// Smaller spaces (mm²) are slivers, not spaces.
const SMALLEST: f64 = 10_000.0;

/// A space closed off by walls: its edge, and the edges of what stands free
/// inside it.
#[derive(Clone, Debug, PartialEq)]
pub struct Space {
    pub outer: Vec<Point>,
    pub holes: Vec<Vec<Point>>,
}

/// A ring's area, positive when it turns from x towards y.
fn signed_area(ring: &[Point]) -> f64 {
    let Some(&o) = ring.first() else { return 0.0 };
    edges(ring).map(|(a, b)| (a - o).cross(b - o)).sum::<f64>() / 2.0
}

fn edges(ring: &[Point]) -> impl Iterator<Item = (Point, Point)> + '_ {
    (0..ring.len()).map(|i| (ring[i], ring[(i + 1) % ring.len()]))
}

fn contains(ring: &[Point], p: Point) -> bool {
    edges(ring)
        .filter(|(a, b)| {
            (a.y > p.y) != (b.y > p.y) && p.x < a.x + (b.x - a.x) * (p.y - a.y) / (b.y - a.y)
        })
        .count()
        % 2
        == 1
}

/// Where the segments cross, if they do.
fn crossing((a, b): (Point, Point), (c, d): (Point, Point)) -> Option<Point> {
    let (v, w) = (b - a, d - c);
    let den = v.cross(w);
    if den.abs() < 1e-9 * v.hypot() * w.hypot() {
        return None;
    }
    let (t, u) = ((c - a).cross(w) / den, (c - a).cross(v) / den);
    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then(|| a + v * t)
}

impl Space {
    fn rings(&self) -> impl Iterator<Item = &Vec<Point>> {
        std::iter::once(&self.outer).chain(&self.holes)
    }

    fn edges(&self) -> impl Iterator<Item = (Point, Point)> + '_ {
        self.rings().flat_map(|r| edges(r))
    }

    /// Its area (mm²), without the holes.
    pub fn area(&self) -> f64 {
        let holes: f64 = self.holes.iter().map(|h| signed_area(h).abs()).sum();
        signed_area(&self.outer).abs() - holes
    }

    /// True inside the space; false in a hole.
    pub fn contains(&self, p: Point) -> bool {
        self.stretches(p.y).iter().any(|s| s.0 < p.x && p.x < s.1)
    }

    /// The stretches of the level line at `y` that lie inside.
    fn stretches(&self, y: f64) -> Vec<(f64, f64)> {
        let mut xs: Vec<f64> = self
            .edges()
            .filter(|(a, b)| (a.y > y) != (b.y > y))
            .map(|(a, b)| a.x + (b.x - a.x) * (y - a.y) / (b.y - a.y))
            .collect();
        xs.sort_by(f64::total_cmp);
        xs.as_chunks::<2>().0.iter().map(|c| (c[0], c[1])).collect()
    }

    /// True when the boxes round the two overlap.
    fn near(&self, other: &Space) -> bool {
        let span = |s: &Space, of: fn(&Point) -> f64| {
            s.outer
                .iter()
                .map(of)
                .fold((f64::MAX, f64::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)))
        };
        [(|p: &Point| p.x) as fn(&Point) -> f64, |p| p.y]
            .into_iter()
            .all(|of| {
                let (a, b) = (span(self, of), span(other, of));
                a.0 < b.1 && b.0 < a.1
            })
    }

    /// The area (mm²) shared with `other`.
    pub fn overlap(&self, other: &Space) -> f64 {
        if !self.near(other) {
            return 0.0;
        }
        // between two heights where nothing starts, ends or crosses, the
        // shared width changes evenly: its middle gives the area
        let mut ys: Vec<f64> = self.edges().chain(other.edges()).map(|e| e.0.y).collect();
        for a in self.edges() {
            ys.extend(other.edges().filter_map(|b| crossing(a, b)).map(|p| p.y));
        }
        ys.sort_by(f64::total_cmp);
        ys.windows(2)
            .filter(|w| w[1] - w[0] > 1e-9)
            .map(|w| {
                let y = (w[0] + w[1]) / 2.0;
                let theirs = other.stretches(y);
                let shared: f64 = self
                    .stretches(y)
                    .iter()
                    .flat_map(|a| theirs.iter().map(move |b| a.1.min(b.1) - a.0.max(b.0)))
                    .filter(|len| *len > 0.0)
                    .sum();
                shared * (w[1] - w[0])
            })
            .sum()
    }

    /// What is left of it without `cuts`, largest first: itself when none
    /// reaches it. Leftovers too small to be a space are dropped.
    pub fn without(&self, cuts: &[Vec<Point>]) -> Vec<Space> {
        let cuts: Vec<Space> = cuts
            .iter()
            .filter(|c| c.len() > 2)
            .map(|c| Space {
                outer: c.clone(),
                holes: Vec::new(),
            })
            .filter(|c| self.overlap(c) >= SMALLEST)
            .collect();
        if cuts.is_empty() {
            return vec![self.clone()];
        }
        // One cut at a time: two side by side and a hair out of line can't
        // confuse the tracing when it never sees both as new. Should a cut
        // still go wrong because of those before it, another goes last.
        let mut best: Option<(f64, Vec<Space>)> = None;
        for last in 0..cuts.len() {
            let mut left = vec![self.clone()];
            let mut off = 0.0;
            for cut in cuts[last..].iter().chain(&cuts[..last]) {
                let mut next = Vec::new();
                for part in &left {
                    let (wrong, rest) = part.without_one(cut);
                    off += wrong;
                    next.extend(rest);
                }
                left = next;
            }
            if best.as_ref().is_none_or(|b| off < b.0) {
                best = Some((off, left));
            }
            if off == 0.0 {
                break;
            }
        }
        let mut left = best.map(|b| b.1).unwrap_or_default();
        left.sort_by(|a, b| b.area().total_cmp(&a.area()));
        left
    }

    /// [`Space::without`] for a single cut, and by how much (mm²) its area is
    /// wrong: 0 when it is as good as exact.
    fn without_one(&self, cut: &Space) -> (f64, Vec<Space>) {
        if self.overlap(cut) < SMALLEST {
            return (0.0, vec![self.clone()]);
        }
        // At exactly the distance where two points become one, rounding can
        // make one step of the tracing say yes and the next no, and whole
        // spaces get lost. So the area is checked, and if it is off, the cut
        // is moved by less than can be seen. Tiny steps left by an earlier cut
        // can do the same: smoothing them away is tried next.
        let want = self.area() - self.overlap(cut);
        let rings = self.edges().chain(cut.edges());
        let around: f64 = rings.map(|(a, b)| a.distance(b)).sum();
        let slack = SMALLEST + HAIR * around;
        let mut best = (f64::INFINITY, Vec::new());
        for step in STEPS {
            let from = self.smoothed(step);
            for by in [Vec2::ZERO].into_iter().chain(NUDGES) {
                let left = from.cut_by(cut, by);
                let off = (left.iter().map(Space::area).sum::<f64>() - want).abs();
                if off <= slack {
                    return (0.0, left);
                }
                if off < best.0 {
                    best = (off, left);
                }
            }
        }
        best
    }

    /// The same without edges up to `step` long.
    fn smoothed(&self, step: f64) -> Space {
        let ring = |r: &Vec<Point>| {
            let mut out: Vec<Point> = Vec::with_capacity(r.len());
            for p in r {
                if out.last().is_none_or(|l| l.distance(*p) > step) {
                    out.push(*p);
                }
            }
            while out.len() > 1 && out[0].distance(out[out.len() - 1]) <= step {
                out.pop();
            }
            if out.len() < 3 { r.clone() } else { out }
        };
        Space {
            outer: ring(&self.outer),
            holes: self.holes.iter().map(ring).collect(),
        }
    }

    /// What is left without `cut`, moved `by`.
    fn cut_by(&self, cut: &Space, by: Vec2) -> Vec<Space> {
        // everything but what is left counts as wall
        let taken = self.holes.iter().filter(|h| h.len() > 2);
        let mut solids: Vec<Solid> = taken
            .cloned()
            .chain([cut.outer.iter().map(|p| *p + by).collect()])
            .map(Solid::new)
            .collect();
        let edge = solids.len();
        solids.push(Solid::new(self.outer.clone()));
        let gaps = hair_gaps(&solids);
        solids.extend(gaps);
        trace(&solids, |p| {
            !solids[edge].contains(p)
                || (solids.iter().enumerate()).any(|(i, s)| i != edge && s.contains(p))
        })
    }

    /// A point well inside: the middle if that is inside, else the middle of
    /// a roomy part.
    pub fn inside_point(&self) -> Point {
        let Some(&o) = self.outer.first() else {
            return Point::ZERO;
        };
        let (mut area, mut sum) = (0.0, Vec2::ZERO);
        for (a, b) in edges(&self.outer) {
            let (a, b) = (a - o, b - o);
            let k = a.cross(b);
            area += k;
            sum += (a + b) * k;
        }
        if area.abs() > 1e-9 {
            let middle = o + sum / (3.0 * area);
            if self.contains(middle) {
                return middle;
            }
        }
        let mut ys: Vec<f64> = self.edges().map(|e| e.0.y).collect();
        ys.sort_by(f64::total_cmp);
        let mut best = (0.0, o);
        for w in ys.windows(2) {
            let y = (w[0] + w[1]) / 2.0;
            for (a, b) in self.stretches(y) {
                let room = (b - a).min(w[1] - w[0]);
                if room > best.0 {
                    best = (room, Point::new((a + b) / 2.0, y));
                }
            }
        }
        best.1
    }
}

/// One wall's outline and the box around it.
struct Solid {
    ring: Vec<Point>,
    lo: Point,
    hi: Point,
}

impl Solid {
    fn new(ring: Vec<Point>) -> Solid {
        let (mut lo, mut hi) = (ring[0], ring[0]);
        for p in &ring {
            lo = Point::new(lo.x.min(p.x), lo.y.min(p.y));
            hi = Point::new(hi.x.max(p.x), hi.y.max(p.y));
        }
        Solid { ring, lo, hi }
    }

    fn contains(&self, p: Point) -> bool {
        if p.x < self.lo.x || p.x > self.hi.x || p.y < self.lo.y || p.y > self.hi.y {
            return false;
        }
        // winding, so an outline that crosses itself still counts as wall
        let mut turns = 0;
        for (a, b) in edges(&self.ring) {
            let side = (b - a).cross(p - a);
            if a.y <= p.y && b.y > p.y && side > 0.0 {
                turns += 1;
            } else if a.y > p.y && b.y <= p.y && side < 0.0 {
                turns -= 1;
            }
        }
        turns != 0
    }
}

/// Points, with those within `SAME` of one another made one.
#[derive(Default)]
struct Points {
    at: Vec<Point>,
    cells: HashMap<(i64, i64), Vec<usize>>,
}

impl Points {
    fn id(&mut self, p: Point) -> usize {
        let cell = |v: f64| (v / SAME).floor() as i64;
        let (cx, cy) = (cell(p.x), cell(p.y));
        for x in cx - 1..=cx + 1 {
            for y in cy - 1..=cy + 1 {
                let near = self.cells.get(&(x, y)).into_iter().flatten();
                if let Some(&i) = near.into_iter().find(|&&i| self.at[i].distance(p) <= SAME) {
                    return i;
                }
            }
        }
        self.at.push(p);
        self.cells
            .entry((cx, cy))
            .or_default()
            .push(self.at.len() - 1);
        self.at.len() - 1
    }
}

/// How far apart two segments that don't cross are.
fn apart((a, b): (Point, Point), (c, d): (Point, Point)) -> f64 {
    let to = |p: Point, a: Point, b: Point| {
        let v = b - a;
        let t = ((p - a).dot(v) / v.hypot2()).clamp(0.0, 1.0);
        p.distance(a + v * t)
    };
    (to(a, c, d).min(to(b, c, d))).min(to(c, a, b).min(to(d, a, b)))
}

/// The gaps too narrow to see between two walls, as solids.
fn hair_gaps(solids: &[Solid]) -> Vec<Solid> {
    let mut out = Vec::new();
    for (i, s) in solids.iter().enumerate() {
        for t in &solids[i + 1..] {
            let far = |lo: f64, hi: f64| lo > hi + HAIR;
            if far(s.lo.x, t.hi.x)
                || far(t.lo.x, s.hi.x)
                || far(s.lo.y, t.hi.y)
                || far(t.lo.y, s.hi.y)
            {
                continue;
            }
            for e in edges(&s.ring) {
                out.extend(edges(&t.ring).filter_map(|f| hair_gap(e, f)));
            }
        }
    }
    out
}

/// The gap between two edges that come within `HAIR` without touching.
fn hair_gap(e: (Point, Point), f: (Point, Point)) -> Option<Solid> {
    let (v, w) = (e.1 - e.0, f.1 - f.0);
    let (vl, wl) = (v.hypot(), w.hypot());
    // edges at more than 60 degrees face each other nowhere
    if vl <= SAME || wl <= SAME || v.dot(w).abs() < 0.5 * vl * wl {
        return None;
    }
    let (v, w) = (v / vl, w / wl);
    // quickly: both ends well to one side
    let off = |p: Point| w.cross(p - f.0);
    let (o0, o1) = (off(e.0), off(e.1));
    if o0.min(o1) > HAIR || o0.max(o1) < -HAIR || crossing(e, f).is_some() {
        return None;
    }
    let gap = apart(e, f);
    if !(1e-6..=HAIR + 1e-6).contains(&gap) {
        return None;
    }
    // the part of `e` beside `f` and near it
    let (mut from, mut to) = (0.0_f64, vl);
    let mut keep = |at: f64, slope: f64, lo: f64, hi: f64| {
        if slope.abs() < 1e-12 {
            if at < lo || at > hi {
                to = -1.0;
            }
        } else {
            let (p, q) = ((lo - at) / slope, (hi - at) / slope);
            from = from.max(p.min(q));
            to = to.min(p.max(q));
        }
    };
    keep((e.0 - f.0).dot(w), v.dot(w), 0.0, wl);
    keep(o0, w.cross(v), -2.0 * HAIR, 2.0 * HAIR);
    if to - from <= 1e-6 {
        return None;
    }
    let (p, q) = (e.0 + v * from, e.0 + v * to);
    let on_f = |p: Point| f.0 + w * (p - f.0).dot(w);
    Some(Solid::new(vec![p, q, on_f(q), on_f(p)]))
}

/// Every wall edge, cut where it meets another.
fn cut_edges(solids: &[Solid]) -> Vec<(Point, Point)> {
    let mut all: Vec<(Point, Point)> = solids.iter().flat_map(|s| edges(&s.ring)).collect();
    all.retain(|(a, b)| a.distance(*b) > SAME);
    all.sort_by(|p, q| p.0.x.min(p.1.x).total_cmp(&q.0.x.min(q.1.x)));
    let mut cuts: Vec<Vec<Point>> = vec![Vec::new(); all.len()];
    // whether `p` is on an edge
    let near = |(a, b): (Point, Point), p: Point| {
        let v = b - a;
        let t = (p - a).dot(v) / v.hypot2();
        let q = a + v * t;
        (0.0..=1.0).contains(&t) && q.distance(p) <= SAME
    };
    for i in 0..all.len() {
        let e = all[i];
        let (right, lo, hi) = (e.0.x.max(e.1.x), e.0.y.min(e.1.y), e.0.y.max(e.1.y));
        for j in i + 1..all.len() {
            let f = all[j];
            if f.0.x.min(f.1.x) > right + SAME {
                break;
            }
            if f.0.y.min(f.1.y) > hi + SAME || f.0.y.max(f.1.y) < lo - SAME {
                continue;
            }
            for (on_edge, k, ends) in [(e, i, f), (f, j, e)] {
                for p in [ends.0, ends.1] {
                    if near(on_edge, p) {
                        cuts[k].push(p);
                    }
                }
            }
            if let Some(p) = crossing(e, f) {
                cuts[i].push(p);
                cuts[j].push(p);
            }
        }
    }
    all.into_iter()
        .zip(cuts)
        .flat_map(|((a, b), mut c)| {
            let v = b - a;
            c.extend([a, b]);
            c.sort_by(|p, q| (*p - a).dot(v).total_cmp(&(*q - a).dot(v)));
            c.windows(2).map(|w| (w[0], w[1])).collect::<Vec<_>>()
        })
        .collect()
}

/// Close the small breaks rounding may leave: join each piece that leads nowhere to the nearest that comes from
/// nowhere.
fn bridge(at: &[Point], next: &mut [Vec<usize>]) {
    let mut spare = vec![0i32; at.len()];
    for (i, out) in next.iter().enumerate() {
        spare[i] -= out.len() as i32;
        out.iter().for_each(|&j| spare[j] += 1);
    }
    let ends: Vec<usize> = (0..at.len()).filter(|&i| spare[i] > 0).collect();
    let starts: Vec<usize> = (0..at.len()).filter(|&i| spare[i] < 0).collect();
    let mut pairs: Vec<(f64, usize, usize)> = ends
        .iter()
        .flat_map(|&e| starts.iter().map(move |&s| (at[e].distance(at[s]), e, s)))
        .filter(|p| p.0 <= BRIDGE)
        .collect();
    pairs.sort_by(|a, b| a.0.total_cmp(&b.0).then((a.1, a.2).cmp(&(b.1, b.2))));
    for (_, e, s) in pairs {
        while spare[e] > 0 && spare[s] < 0 {
            next[e].push(s);
            spare[e] -= 1;
            spare[s] += 1;
        }
    }
}

/// `ring` without the points on a straight line, starting at its first corner.
fn tidy(mut ring: Vec<Point>) -> Vec<Point> {
    loop {
        let n = ring.len();
        if n < 3 {
            return Vec::new();
        }
        let flat = (0..n).find(|&i| {
            let (a, p, b) = (ring[(i + n - 1) % n], ring[i], ring[(i + 1) % n]);
            let v = b - a;
            let len = v.hypot();
            len <= SAME || (p - a).cross(v).abs() / len <= SAME / 2.0
        });
        match flat {
            Some(i) => ring.remove(i),
            None => break,
        };
    }
    let key = |p: &Point| (p.x.round(), p.y.round());
    let first = (0..ring.len())
        .min_by(|&i, &j| {
            key(&ring[i])
                .partial_cmp(&key(&ring[j]))
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .unwrap_or(0);
    ring.rotate_left(first);
    ring
}

/// The outer edge of every group of walls that hang together, wherever it
/// stands free: what walls inside one of them do changes nothing.
pub fn outsides(outlines: &[WallOutline]) -> Vec<Vec<Point>> {
    /// Between the walls and a frame round them (mm), and the frame itself.
    const AWAY: f64 = 1000.0;
    let mut solids = wall_solids(outlines);
    let Some((lo, hi)) = (solids.iter())
        .map(|s| (s.lo, s.hi))
        .reduce(|(a, b), (c, d)| {
            (
                Point::new(a.x.min(c.x), a.y.min(c.y)),
                Point::new(b.x.max(d.x), b.y.max(d.y)),
            )
        })
    else {
        return Vec::new();
    };
    // what is between the walls and the frame has the outer edges as holes
    let (l, t, r, b) = (lo.x - AWAY, lo.y - AWAY, hi.x + AWAY, hi.y + AWAY);
    let side = |x0: f64, y0: f64, x1: f64, y1: f64| {
        Solid::new(vec![
            Point::new(x0, y0),
            Point::new(x1, y0),
            Point::new(x1, y1),
            Point::new(x0, y1),
        ])
    };
    solids.extend([
        side(l - AWAY, t - AWAY, r + AWAY, t),
        side(l - AWAY, b, r + AWAY, b + AWAY),
        side(l - AWAY, t - AWAY, l, b + AWAY),
        side(r, t - AWAY, r + AWAY, b + AWAY),
    ]);
    let free = trace(&solids, |p| solids.iter().any(|s| s.contains(p)));
    let corner = Point::new(l + AWAY / 2.0, t + AWAY / 2.0);
    (free.into_iter())
        .find(|s| contains(&s.outer, corner))
        .map(|s| s.holes)
        .unwrap_or_default()
}

/// The spaces the walls close off, largest first.
pub fn spaces(outlines: &[WallOutline]) -> Vec<Space> {
    let solids = wall_solids(outlines);
    trace(&solids, |p| solids.iter().any(|s| s.contains(p)))
}

/// Walls as solids, with the gaps between them too narrow to see.
fn wall_solids(outlines: &[WallOutline]) -> Vec<Solid> {
    let mut solids: Vec<Solid> = outlines
        .iter()
        .map(WallOutline::polygon)
        .filter(|r| r.iter().all(|p| p.is_finite()) && signed_area(r).abs() > 1e-6)
        .map(Solid::new)
        .collect();
    let gaps = hair_gaps(&solids);
    solids.extend(gaps);
    solids
}

/// The spaces between `solids` where `wall` says there is none, largest first.
fn trace(solids: &[Solid], wall: impl Fn(Point) -> bool) -> Vec<Space> {
    // the pieces between wall and free space, free space on the side reached
    // by turning from x towards y
    let mut points = Points::default();
    let mut next: Vec<Vec<usize>> = Vec::new();
    for (a, b) in cut_edges(solids) {
        let v = b - a;
        if v.hypot() <= SAME {
            continue;
        }
        let side = Vec2::new(-v.y, v.x) / v.hypot() * LOOK;
        let mid = a.midpoint(b);
        let (a, b) = match (wall(mid + side), wall(mid - side)) {
            (false, true) => (a, b),
            (true, false) => (b, a),
            _ => continue,
        };
        let (a, b) = (points.id(a), points.id(b));
        next.resize(points.at.len(), Vec::new());
        if a != b && !next[a].contains(&b) {
            next[a].push(b);
        }
    }
    let at = points.at;
    bridge(&at, &mut next);

    // follow them round
    let (mut outers, mut holes) = (Vec::new(), Vec::new());
    for start in 0..at.len() {
        while let Some(second) = next[start].pop() {
            let mut ring = vec![at[start]];
            let (mut from, mut cur) = (start, second);
            let closed = loop {
                if cur == start {
                    break true;
                }
                ring.push(at[cur]);
                // turn as far towards the free side as possible
                let dir = at[cur] - at[from];
                let turn = |&j: &usize| {
                    let d = at[j] - at[cur];
                    dir.cross(d).atan2(dir.dot(d))
                };
                let best = (0..next[cur].len())
                    .max_by(|&i, &j| turn(&next[cur][i]).total_cmp(&turn(&next[cur][j])));
                let Some(i) = best else { break false };
                (from, cur) = (cur, next[cur].swap_remove(i));
            };
            if !closed {
                continue;
            }
            let ring = tidy(ring);
            let area = signed_area(&ring);
            if area > 0.0 {
                outers.push((area, ring));
            } else if area < 0.0 {
                holes.push(ring);
            }
        }
    }

    let mut out: Vec<Space> = outers
        .into_iter()
        .map(|(_, outer)| Space {
            outer,
            holes: Vec::new(),
        })
        .collect();
    for h in holes {
        let p = h[0].midpoint(h[1]);
        let home = (0..out.len())
            .filter(|&i| contains(&out[i].outer, p))
            .min_by(|&i, &j| {
                let area = |i: usize| signed_area(&out[i].outer);
                area(i).total_cmp(&area(j))
            });
        if let Some(i) = home {
            out[i].holes.push(h);
        }
    }
    out.retain(|s| s.area() >= SMALLEST);
    let first = |s: &Space| (s.outer[0].x.round(), s.outer[0].y.round());
    for s in &mut out {
        s.holes
            .sort_by(|a, b| a[0].x.total_cmp(&b[0].x).then(a[0].y.total_cmp(&b[0].y)));
    }
    out.sort_by(|a, b| {
        (b.area().round().total_cmp(&a.area().round())).then_with(|| {
            first(a)
                .partial_cmp(&first(b))
                .unwrap_or(std::cmp::Ordering::Equal)
        })
    });
    out
}
