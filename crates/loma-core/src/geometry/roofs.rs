//! Roofs from rectangular pieces: each piece's slopes, how far it runs on into
//! the one it meets, and which part of it is the highest. Worked out whenever
//! it is needed, never saved.
//!
//! A piece is a handful of planes rising inwards from its sides; its surface
//! is the lowest of them. Everything here is convex, so cutting one piece by
//! another is exact: no slivers lost, nothing counted twice.

use kurbo::Vec2;

use super::Point;
use crate::model::{Covering, ObjectId, ObjectKind, RoofStyle, StoreyId, normalize_degrees};

/// What a new roof starts with (degrees, mm).
pub const ROOF_PITCH: f64 = 35.0;
pub const LEAN_TO_PITCH: f64 = 15.0;
pub const ROOF_OVERHANG: f64 = 300.0;
pub const PITCH_MIN: f64 = 5.0;
pub const PITCH_MAX: f64 = 60.0;
pub const OVERHANG_MAX: f64 = 1000.0;
pub const ROOF_SIDE_MIN: f64 = 500.0;
pub const ROOF_SIDE_MAX: f64 = 50_000.0;

/// Sides this close (mm) and this much in line lie on each other.
pub(crate) const TOUCH: f64 = 20.0;
pub(crate) const IN_LINE: f64 = 0.999_847; // cos 1°
/// Heights this close (mm) are one.
const LEVEL: f64 = 1e-4;
/// Smaller pieces (mm²) are left out.
const SPECK: f64 = 1.0;

/// A place above the plan: `up` mm above the ground.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct High {
    pub at: Point,
    pub up: f64,
}

/// A slope: how high it is anywhere on the plan.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plane {
    /// How much it rises for each mm.
    pub rise: Vec2,
    pub from: Point,
    pub up: f64,
}

impl Plane {
    pub fn at(&self, p: Point) -> f64 {
        self.up + self.rise.dot(p - self.from)
    }
}

/// One slope of a piece.
#[derive(Clone, Debug, PartialEq)]
pub struct RoofFace {
    pub plane: Plane,
    /// All of it, over the eaves and into the piece it runs on into.
    pub outline: Vec<High>,
    /// Where nothing else is higher, in convex parts on the plan.
    pub seen: Vec<Vec<Point>>,
    /// How much of it is seen, along the slope (mm²).
    pub area: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoofLineKind {
    Eaves,
    Ridge,
    Hip,
    Valley,
}

/// A line to draw, where it isn't covered by another piece.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RoofLine {
    pub kind: RoofLineKind,
    pub a: High,
    pub b: High,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RoofPlan {
    pub id: ObjectId,
    pub floor: Option<StoreyId>,
    pub covering: Covering,
    /// The top of the walls it stands on, and its own highest point (mm above
    /// the ground).
    pub base: f64,
    pub top: f64,
    pub faces: Vec<RoofFace>,
    /// The wall between `base` and the slopes at its open ends.
    pub gables: Vec<Vec<High>>,
    /// Round all of it, with the overhang and where it runs on.
    pub eaves: Vec<Point>,
    pub lines: Vec<RoofLine>,
}

impl RoofPlan {
    /// How high it is over `p`; None beside it. (Another piece may be higher.)
    pub fn up_at(&self, p: Point) -> Option<f64> {
        holds(&self.eaves, p, 1e-6).then(|| self.lowest(p))
    }

    fn lowest(&self, p: Point) -> f64 {
        let ups = self.faces.iter().map(|f| f.plane.at(p));
        ups.fold(f64::INFINITY, f64::min)
    }
}

/// A piece of roof as it is in the design.
#[derive(Clone, Debug)]
pub(crate) struct RoofPiece {
    pub id: ObjectId,
    pub floor: Option<StoreyId>,
    pub base: f64,
    pub side: RoofSides,
    pub style: RoofStyle,
    pub pitch: f64,
    pub overhang: f64,
    pub covering: Covering,
    /// Which sides lie against a wall of the floor above.
    pub against: [bool; 4],
}

/// The rectangle of a piece. Its sides in order: the back (the high side of a
/// single slope), an end, the front, the other end.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RoofSides {
    pub center: Point,
    /// Outwards from each side.
    pub out: [Vec2; 4],
    /// From the middle to each side.
    pub half: [f64; 4],
}

impl RoofSides {
    pub fn new(center: Point, length: f64, width: f64, rotation: f64) -> RoofSides {
        let (s, c) = rotation.to_radians().sin_cos();
        let (u, v) = (Vec2::new(c, s), Vec2::new(-s, c));
        RoofSides {
            center,
            out: [-v, u, v, -u],
            half: [width / 2.0, length / 2.0, width / 2.0, length / 2.0],
        }
    }

    /// The corners with each side moved out: the one before side `i` is at `i`.
    pub fn corners(&self, more: [f64; 4]) -> [Point; 4] {
        let to = |i: usize| self.out[i] * (self.half[i] + more[i]);
        [0, 1, 2, 3].map(|i| self.center + to(i) + to((i + 3) % 4))
    }

    pub fn ends(&self, i: usize) -> (Point, Point) {
        let c = self.corners([0.0; 4]);
        (c[i], c[(i + 1) % 4])
    }

    /// How far `p` is out from side `i`.
    pub fn off(&self, i: usize, p: Point) -> f64 {
        (p - self.center).dot(self.out[i]) - self.half[i]
    }
}

/// The rectangle a roof piece covers; None for anything else.
pub(crate) fn roof_sides(kind: &ObjectKind) -> Option<RoofSides> {
    match kind {
        ObjectKind::Roof {
            center,
            length,
            width,
            rotation,
            ..
        } => Some(RoofSides::new(*center, *length, *width, *rotation)),
        _ => None,
    }
}

/// The corners of a roof piece's rectangle, without its overhang; None for
/// anything else.
pub fn roof_corners(kind: &ObjectKind) -> Option<[Point; 4]> {
    roof_sides(kind).map(|s| s.corners([0.0; 4]))
}

/// The same with its overhang all round.
pub fn roof_edge(kind: &ObjectKind) -> Option<[Point; 4]> {
    let ObjectKind::Roof { overhang, .. } = kind else {
        return None;
    };
    roof_sides(kind).map(|s| s.corners([*overhang; 4]))
}

/// Bring the numbers of a roof from outside (a file, a person) into range.
/// True if any changed.
pub fn mend_roof(kind: &mut ObjectKind) -> bool {
    let before = kind.clone();
    if let ObjectKind::Roof {
        length,
        width,
        rotation,
        pitch,
        overhang,
        ..
    } = kind
    {
        *rotation = normalize_degrees(*rotation);
        *length = length.clamp(ROOF_SIDE_MIN, ROOF_SIDE_MAX);
        *width = width.clamp(ROOF_SIDE_MIN, ROOF_SIDE_MAX);
        *pitch = pitch.clamp(PITCH_MIN, PITCH_MAX);
        *overhang = overhang.clamp(0.0, OVERHANG_MAX);
        return *kind != before && kind.is_finite();
    }
    false
}

/// True inside a convex ring (or within `by` of it).
fn holds(ring: &[Point], p: Point, by: f64) -> bool {
    edges(ring).all(|(a, b)| (b - a).cross(p - a) >= -by * (b - a).hypot())
}

fn edges(ring: &[Point]) -> impl Iterator<Item = (Point, Point)> + '_ {
    (0..ring.len()).map(|i| (ring[i], ring[(i + 1) % ring.len()]))
}

/// The part of a convex ring where `side` isn't below zero (`side` is straight).
/// No corner comes twice: an edge without length has no side to cut along.
fn clip(ring: &[Point], side: impl Fn(Point) -> f64) -> Vec<Point> {
    let mut out = Vec::with_capacity(ring.len() + 1);
    for (a, b) in edges(ring) {
        let (x, y) = (side(a), side(b));
        if x >= 0.0 {
            out.push(a);
        }
        if (x > 0.0 && y < 0.0) || (x < 0.0 && y > 0.0) {
            out.push(a.lerp(b, x / (x - y)));
        }
    }
    let same = |a: &Point, b: &Point| a.distance_squared(*b) < 1e-12;
    out.dedup_by(|a, b| same(a, b));
    while out.len() > 1 && same(&out[0], &out[out.len() - 1]) {
        out.pop();
    }
    out
}

fn area(ring: &[Point]) -> f64 {
    (1..ring.len().saturating_sub(1))
        .map(|i| (ring[i] - ring[0]).cross(ring[i + 1] - ring[0]))
        .sum::<f64>()
        / 2.0
}

/// `part` without the convex `cut`, in convex parts, added to `left`.
fn cut_away(mut part: Vec<Point>, cut: &[Point], left: &mut Vec<Vec<Point>>) {
    for (a, b) in edges(cut) {
        let side = |p: Point| (b - a).cross(p - a);
        let beyond = clip(&part, |p| -side(p));
        if area(&beyond) > SPECK {
            left.push(beyond);
        }
        part = clip(&part, side);
        if area(&part) <= SPECK {
            return;
        }
    }
}

/// From..to along a segment, both 0..=1.
type Span = (f64, f64);

/// `spans` without `cut`.
fn leave_out(spans: &mut Vec<Span>, cut: Span) {
    *spans = spans
        .iter()
        .flat_map(|&(a, b)| [(a, b.min(cut.0)), (a.max(cut.1), b)])
        .filter(|(a, b)| b - a > 1e-9)
        .collect();
}

/// The part of `span` where a straight value from `x` (at 0) to `y` (at 1)
/// isn't below zero.
fn keep(span: &mut Span, x: f64, y: f64) {
    if x < 0.0 && y < 0.0 {
        *span = (1.0, 0.0);
    } else if x < 0.0 {
        span.0 = span.0.max(x / (x - y));
    } else if y < 0.0 {
        span.1 = span.1.min(x / (x - y));
    }
}

/// The part of `a`..`b` inside a convex ring.
fn span_in(ring: &[Point], a: Point, b: Point) -> Span {
    let mut span = (0.0, 1.0);
    for (c, d) in edges(ring) {
        let v = d - c;
        if v.hypot() > 1e-9 {
            keep(&mut span, v.cross(a - c), v.cross(b - c));
        }
    }
    span
}

/// A piece with what its neighbours make of it.
struct Shaped {
    /// Each side moved out by this: its overhang, or how far it runs on.
    more: [f64; 4],
    /// Sides that run on into another piece.
    runs_on: [bool; 4],
    planes: Vec<Plane>,
    /// Each plane's part of the piece, and what of it can hide lower pieces
    /// that stand lower than this one: without the overhang.
    rings: Vec<Vec<Point>>,
    bodies: Vec<Vec<Point>>,
    eaves: Vec<Point>,
    lo: Point,
    hi: Point,
}

fn slope(p: &RoofPiece) -> f64 {
    p.pitch.to_radians().tan()
}

/// Which sides the roof rises from.
fn rising(style: RoofStyle) -> [bool; 4] {
    match style {
        RoofStyle::Gable => [true, false, true, false],
        RoofStyle::Hip => [true; 4],
        RoofStyle::Slope => [false, false, true, false],
        RoofStyle::Flat => [false; 4],
    }
}

/// The side of `b` that side `i` of `a` lies on, whole.
fn lies_on(a: &RoofPiece, i: usize, b: &RoofPiece) -> Option<usize> {
    let j = (0..4).find(|&j| a.side.out[i].dot(b.side.out[j]) < -IN_LINE)?;
    let (s, e) = a.side.ends(i);
    let on = |p: Point| {
        b.side.off(j, p).abs() <= TOUCH
            && b.side.off((j + 1) % 4, p) <= TOUCH
            && b.side.off((j + 3) % 4, p) <= TOUCH
    };
    (on(s) && on(e)).then_some(j)
}

fn shape(pieces: &[RoofPiece], i: usize, near: &[usize]) -> Shaped {
    let p = &pieces[i];
    let mut more = [p.overhang; 4];
    let mut runs_on = [false; 4];
    let peak = p.base + slope(p) * p.side.half[0];
    for side in 0..4 {
        if p.against[side] {
            more[side] = 0.0;
        }
        for &n in near {
            let other = &pieces[n];
            let Some(on) = lies_on(p, side, other) else {
                continue;
            };
            more[side] = 0.0;
            let can = side % 2 == 1 && matches!(p.style, RoofStyle::Gable | RoofStyle::Hip);
            let top = match other.style {
                RoofStyle::Hip => other.side.half[0].min(other.side.half[1]),
                RoofStyle::Gable => other.side.half[0],
                RoofStyle::Slope => other.side.half[0] * 2.0,
                RoofStyle::Flat => 0.0,
            } * slope(other)
                + other.base;
            if can && rising(other.style)[on] && peak > other.base && top >= peak - 1.0 {
                more[side] = (peak - other.base) / slope(other);
                runs_on[side] = true;
                break;
            }
        }
    }
    let rises = rising(p.style);
    let mut planes: Vec<Plane> = (0..4)
        .filter(|&s| rises[s] && !runs_on[s])
        .map(|s| Plane {
            rise: -p.side.out[s] * slope(p),
            from: p.side.ends(s).0,
            up: p.base,
        })
        .collect();
    if planes.is_empty() {
        planes.push(Plane {
            rise: Vec2::ZERO,
            from: p.side.center,
            up: p.base,
        });
    }
    let eaves = p.side.corners(more).to_vec();
    let parts = |ring: &[Point]| -> Vec<Vec<Point>> {
        (0..planes.len())
            .map(|k| {
                planes
                    .iter()
                    .enumerate()
                    .filter(|(j, _)| *j != k)
                    .fold(ring.to_vec(), |ring, (_, other)| {
                        clip(&ring, |q| other.at(q) - planes[k].at(q))
                    })
            })
            .collect()
    };
    let body = p
        .side
        .corners([0, 1, 2, 3].map(|s| if runs_on[s] { more[s] } else { 0.0 }));
    let (mut lo, mut hi) = (eaves[0], eaves[0]);
    for q in &eaves {
        lo = Point::new(lo.x.min(q.x), lo.y.min(q.y));
        hi = Point::new(hi.x.max(q.x), hi.y.max(q.y));
    }
    Shaped {
        rings: parts(&eaves),
        bodies: parts(&body),
        more,
        runs_on,
        planes,
        eaves,
        lo,
        hi,
    }
}

/// Every pair whose boxes come within a little of each other, by piece.
fn neighbours(boxes: &[(Point, Point)], floors: &[Option<StoreyId>]) -> Vec<Vec<usize>> {
    let mut order: Vec<usize> = (0..boxes.len()).collect();
    order.sort_by(|a, b| boxes[*a].0.x.total_cmp(&boxes[*b].0.x));
    let mut near = vec![Vec::new(); boxes.len()];
    for (k, &a) in order.iter().enumerate() {
        for &b in &order[k + 1..] {
            if boxes[b].0.x > boxes[a].1.x + TOUCH {
                break;
            }
            if floors[a] == floors[b]
                && boxes[b].0.y <= boxes[a].1.y + TOUCH
                && boxes[a].0.y <= boxes[b].1.y + TOUCH
            {
                near[a].push(b);
                near[b].push(a);
            }
        }
    }
    near
}

/// The pieces of a design's roofs, as they meet. Pieces on different floors
/// have nothing to do with each other.
pub(crate) fn join_roofs(pieces: &[RoofPiece]) -> Vec<RoofPlan> {
    let floors: Vec<_> = pieces.iter().map(|p| p.floor).collect();
    let boxes: Vec<_> = pieces
        .iter()
        .map(|p| {
            let c = p.side.corners([p.overhang; 4]);
            let of = |f: fn(f64, f64) -> f64| {
                (c[1..].iter()).fold(c[0], |m, q| Point::new(f(m.x, q.x), f(m.y, q.y)))
            };
            (of(f64::min), of(f64::max))
        })
        .collect();
    let near = neighbours(&boxes, &floors);
    let shaped: Vec<Shaped> = (0..pieces.len())
        .map(|i| shape(pieces, i, &near[i]))
        .collect();
    let boxes: Vec<_> = shaped.iter().map(|s| (s.lo, s.hi)).collect();
    let mut near = neighbours(&boxes, &floors);
    // the highest first: they hide the most
    let peak = |i: usize| {
        let s = &shaped[i];
        let ups = (s.rings.iter().zip(&s.planes)).flat_map(|(r, f)| r.iter().map(|q| f.at(*q)));
        ups.fold(pieces[i].base, f64::max)
    };
    let peaks: Vec<f64> = (0..pieces.len()).map(peak).collect();
    for n in &mut near {
        n.sort_by(|a, b| peaks[*b].total_cmp(&peaks[*a]).then(a.cmp(b)));
    }

    // what of piece `b` can hide piece `a`: eaves floating over a lower roof
    // leave it as it is
    let hiding = |a: usize, b: usize| {
        if pieces[b].base > pieces[a].base + 1.0 {
            &shaped[b].bodies
        } else {
            &shaped[b].rings
        }
    };
    // how much higher `b` must be to hide `a`: of two alike, the earlier is seen
    let lead = |a: usize, b: usize| if b < a { -LEVEL } else { LEVEL };

    let seen: Vec<Vec<Vec<Vec<Point>>>> = (0..pieces.len())
        .map(|a| {
            (shaped[a].rings.iter().zip(&shaped[a].planes))
                .map(|(ring, mine)| {
                    let mut left = vec![ring.clone()];
                    left.retain(|r| area(r) > SPECK);
                    for &b in &near[a] {
                        for (theirs, plane) in hiding(a, b).iter().zip(&shaped[b].planes) {
                            if left.is_empty() {
                                return left;
                            }
                            // (most are lower all over)
                            let higher = |q: &Point| plane.at(*q) - mine.at(*q) > lead(a, b);
                            if !theirs.iter().any(higher) {
                                continue;
                            }
                            let over = clip(theirs, |q| plane.at(q) - mine.at(q) - lead(a, b));
                            if area(&over) > SPECK {
                                let mut next = Vec::new();
                                for part in left {
                                    let shared = edges(&over).fold(part.clone(), |r, (s, e)| {
                                        clip(&r, |q| (e - s).cross(q - s))
                                    });
                                    if area(&shared) > SPECK {
                                        cut_away(part, &over, &mut next);
                                    } else {
                                        next.push(part);
                                    }
                                }
                                left = next;
                            }
                        }
                    }
                    left
                })
                .collect()
        })
        .collect();

    // a piece that is itself wholly hidden hides nothing more
    let hidden: Vec<bool> = seen.iter().map(|s| s.iter().all(Vec::is_empty)).collect();

    // a line of piece `a` where no other hides it
    let visible = |a: usize, kind: RoofLineKind, s: High, e: High, skip: usize| {
        let mut spans = vec![(0.0, 1.0)];
        let along = e.at - s.at;
        let len = along.hypot();
        if len < 1e-6 {
            return Vec::new();
        }
        // just outside an edge, for what goes on there at the same height
        let outside = Vec2::new(along.y, -along.x) / len;
        for &b in &near[a] {
            if spans.is_empty() {
                break;
            }
            if b == skip || hidden[b] {
                continue;
            }
            for (ring, plane) in hiding(a, b).iter().zip(&shaped[b].planes) {
                let mut hide = |by: Vec2, lead: f64| {
                    let (p, q) = (s.at + by, e.at + by);
                    let mut span = span_in(ring, p, q);
                    keep(
                        &mut span,
                        plane.at(p) - s.up - lead,
                        plane.at(q) - e.up - lead,
                    );
                    if span.1 > span.0 {
                        leave_out(&mut spans, span);
                    }
                };
                hide(
                    Vec2::ZERO,
                    if kind == RoofLineKind::Valley {
                        LEVEL * 10.0
                    } else {
                        lead(a, b)
                    },
                );
                if kind == RoofLineKind::Eaves {
                    hide(outside, -2.0);
                }
            }
        }
        let at = |t: f64| High {
            at: s.at + along * t,
            up: s.up + (e.up - s.up) * t,
        };
        spans
            .iter()
            .filter(|(x, y)| (y - x) * len > 1.0)
            .map(|&(x, y)| RoofLine {
                kind,
                a: at(x),
                b: at(y),
            })
            .collect::<Vec<_>>()
    };

    (0..pieces.len())
        .map(|a| {
            let (piece, s) = (&pieces[a], &shaped[a]);
            let mut lines = Vec::new();
            for (k, (ring, plane)) in s.rings.iter().zip(&s.planes).enumerate() {
                if hidden[a] || area(ring) <= SPECK {
                    continue;
                }
                for (p, q) in edges(ring) {
                    let high = |p: Point| High {
                        at: p,
                        up: plane.at(p),
                    };
                    let middle = p.midpoint(q);
                    // shared with another slope of the piece?
                    let with = (s.planes.iter().enumerate())
                        .find(|(j, o)| *j != k && (o.at(middle) - plane.at(middle)).abs() < 1e-3);
                    if let Some((j, other)) = with {
                        if j > k {
                            let ridge = plane.rise.dot(other.rise)
                                < -IN_LINE * plane.rise.hypot() * other.rise.hypot();
                            let kind = if ridge {
                                RoofLineKind::Ridge
                            } else {
                                RoofLineKind::Hip
                            };
                            lines.extend(visible(a, kind, high(p), high(q), a));
                        }
                        continue;
                    }
                    // the edge where it runs on is inside the other piece
                    let on_run = (0..4).any(|i| {
                        s.runs_on[i] && (piece.side.off(i, middle) - s.more[i]).abs() < 1e-3
                    });
                    if !on_run {
                        lines.extend(visible(a, RoofLineKind::Eaves, high(p), high(q), a));
                    }
                }
            }
            for &b in near[a].iter().filter(|b| **b > a && !hidden[a]) {
                for (i, mine) in s.planes.iter().enumerate() {
                    for (j, theirs) in shaped[b].planes.iter().enumerate() {
                        if seen[a][i].is_empty() || seen[b][j].is_empty() {
                            continue;
                        }
                        let (x, y) = (&hiding(b, a)[i], &hiding(a, b)[j]);
                        lines.extend(
                            meeting(x, mine, y, theirs)
                                .into_iter()
                                .flat_map(|(s, e)| visible(a, RoofLineKind::Valley, s, e, b)),
                        );
                    }
                }
            }
            let gables = gables(piece, s).into_iter().filter(|g| {
                // one wholly under other pieces is no wall anyone sees
                !gable_covered(g, piece, &near[a], |b, q| {
                    let inside = (hiding(a, b).iter().zip(&shaped[b].planes))
                        .filter(|(r, _)| holds(r, q, 1e-6));
                    inside.map(|(_, f)| f.at(q)).reduce(f64::min)
                })
            });
            RoofPlan {
                id: piece.id,
                floor: piece.floor,
                covering: piece.covering,
                base: piece.base,
                top: peaks[a],
                gables: gables.collect(),
                faces: (s.rings.iter().zip(&s.planes).zip(&seen[a]))
                    .filter(|((ring, _), _)| area(ring) > SPECK)
                    .map(|((ring, plane), seen)| RoofFace {
                        plane: *plane,
                        outline: ring
                            .iter()
                            .map(|p| High {
                                at: *p,
                                up: plane.at(*p),
                            })
                            .collect(),
                        area: seen.iter().map(|r| area(r)).sum::<f64>()
                            * (1.0 + plane.rise.hypot2()).sqrt(),
                        seen: seen.clone(),
                    })
                    .collect(),
                eaves: s.eaves.clone(),
                lines,
            }
        })
        .collect()
}

/// Where two slopes cross, inside both rings.
fn meeting(x: &[Point], mine: &Plane, y: &[Point], theirs: &Plane) -> Option<(High, High)> {
    let tilt = theirs.rise - mine.rise;
    if x.len() < 3 || y.len() < 3 || tilt.hypot() < 1e-9 {
        return None;
    }
    // the crossing line: a point on it and its direction
    let from = x[0];
    let apart = theirs.at(from) - mine.at(from);
    let on = from - tilt * (apart / tilt.hypot2());
    let dir = Vec2::new(-tilt.y, tilt.x) / tilt.hypot();
    let reach = x.iter().map(|p| p.distance(on)).fold(0.0, f64::max) + 1.0;
    let (a, b) = (on - dir * reach, on + dir * reach);
    let (s, t) = (span_in(x, a, b), span_in(y, a, b));
    let (lo, hi) = (s.0.max(t.0), s.1.min(t.1));
    let high = |t: f64| {
        let at = a.lerp(b, t);
        High {
            at,
            up: mine.at(at),
        }
    };
    ((hi - lo) * reach > 0.5).then(|| (high(lo), high(hi)))
}

/// The walls between a piece's base and its slopes.
fn gables(p: &RoofPiece, s: &Shaped) -> Vec<Vec<High>> {
    let rises = rising(p.style);
    if p.style == RoofStyle::Flat {
        return Vec::new();
    }
    let lowest = |q: Point| {
        let ups = s.planes.iter().map(|f| f.at(q));
        ups.fold(f64::INFINITY, f64::min)
    };
    (0..4)
        .filter(|&i| !rises[i] && !s.runs_on[i] && !(p.against[i] && i == 0))
        .map(|i| {
            let (a, b) = p.side.ends(i);
            let high = |at: Point, up: f64| High { at, up };
            let mut out = vec![high(b, p.base), high(a, p.base)];
            let m = a.midpoint(b);
            for q in [a, m, b] {
                let up = lowest(q);
                // (the middle of a single slope is on its line already)
                if up > p.base + 1e-6 && !(q == m && p.style == RoofStyle::Slope) {
                    out.push(high(q, up));
                }
            }
            out
        })
        .collect()
}

fn gable_covered(
    g: &[High],
    p: &RoofPiece,
    near: &[usize],
    other: impl Fn(usize, Point) -> Option<f64>,
) -> bool {
    let (a, b) = (g[1], g[0]);
    let out = a.at.midpoint(b.at) - p.side.center;
    let out = out / out.hypot().max(1e-9);
    // how high the wall is along its foot
    let up = |t: f64| {
        let (mut best, at) = (p.base, a.at.lerp(b.at, t));
        let len = a.at.distance(b.at);
        for (s, e) in (1..g.len()).map(|i| (g[i], g[(i + 1) % g.len()])) {
            let (x, y) = (s.at.distance(a.at) / len, e.at.distance(a.at) / len);
            if (x.min(y)..=x.max(y)).contains(&t) && (y - x).abs() > 1e-9 {
                best = best.max(s.up + (e.up - s.up) * (t - x) / (y - x));
            }
        }
        (at, best)
    };
    [0.02, 0.25, 0.5, 0.75, 0.98].into_iter().all(|t| {
        let (at, top) = up(t);
        let q = at + out;
        near.iter()
            .any(|&b| other(b, q).is_some_and(|h| h >= top - 2.0))
    })
}
