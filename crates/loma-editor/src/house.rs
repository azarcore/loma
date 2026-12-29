//! House geometry: where doors and windows go on walls, filling a room
//! from a click, and what must follow when walls change.

use std::collections::HashMap;

use kurbo::Vec2;
use loma_core::command::Command;
use loma_core::geometry::{Point, Shape, Space};
use loma_core::model::{Color, Document, FloorFinish, ObjectId, ObjectKind, WallAnchor};
use loma_core::query::{clamp_at, house_outlines, wall_frame};

/// Height given to a room with no walls around it (mm).
pub const DEFAULT_ROOM_HEIGHT: f64 = 2500.0;

/// How far from a wall's face a click still places a door or window (mm).
const PLACE_REACH: f64 = 300.0;

/// Every house wall: (its ends, thickness, height).
fn walls(doc: &Document) -> impl Iterator<Item = (Point, Point, f64, f64)> + '_ {
    doc.objects.iter().filter_map(|o| match o.kind {
        ObjectKind::Wall {
            start,
            end,
            thickness,
            height,
        } => Some((start, end, thickness, height)),
        _ => None,
    })
}

fn nearest_on(a: Point, b: Point, p: Point) -> (f64, f64) {
    // (distance from p, distance along a→b of the nearest point)
    let d = b - a;
    let len = d.hypot();
    if len < 1e-9 {
        return (a.distance(p), 0.0);
    }
    let t = ((p - a).dot(d) / (len * len)).clamp(0.0, 1.0);
    ((a + d * t).distance(p), t * len)
}

/// Where a door or window of `width` clicked at `p` goes: on the nearest
/// wall, clear of its corners. None if no wall is near or it's too short.
pub fn place_on_wall(doc: &Document, p: Point, width: f64) -> Option<WallAnchor> {
    let mut best: Option<(f64, ObjectId, f64)> = None;
    for o in &doc.objects {
        let ObjectKind::Wall {
            start,
            end,
            thickness,
            ..
        } = o.kind
        else {
            continue;
        };
        let (dist, along) = nearest_on(start, end, p);
        if dist <= thickness / 2.0 + PLACE_REACH && best.is_none_or(|bst| dist < bst.0) {
            best = Some((dist, o.id, along));
        }
    }
    let (_, wall, along) = best?;
    let at = fit_on_wall(doc, wall, along, width)?;
    Some(WallAnchor { wall, at })
}

/// `at` moved so an opening of `width` fits on `wall`, clear of the walls it
/// meets at its ends.
pub fn fit_on_wall(doc: &Document, wall: ObjectId, at: f64, width: f64) -> Option<f64> {
    let (from, to) = house_outlines(doc).get(&wall)?.run;
    Some(from + clamp_at(to - from, at - from, width)?)
}

/// The plan and 3D colour of a floor finish.
pub fn floor_color(f: FloorFinish) -> Color {
    match f {
        FloorFinish::Wood => Color(226, 203, 168, 255),
        FloorFinish::Tile => Color(214, 224, 228, 255),
        FloorFinish::Carpet => Color(216, 206, 224, 255),
        FloorFinish::Stone => Color(221, 215, 202, 255),
        FloorFinish::Concrete => Color(212, 212, 208, 255),
        FloorFinish::Other => Color(232, 228, 216, 255),
    }
}

/// Floor area of a room (mm²), without its holes.
pub fn room_area(shape: &Shape, holes: &[Shape]) -> f64 {
    shape.area().abs() - holes.iter().map(|h| h.area().abs()).sum::<f64>()
}

/// The space a room's floor covers; None for other kinds.
pub fn room_space(kind: &ObjectKind) -> Option<Space> {
    let ObjectKind::Room { shape, holes, .. } = kind else {
        return None;
    };
    Some(Space {
        outer: shape.flatten(10.0),
        holes: holes.iter().map(|h| h.flatten(10.0)).collect(),
    })
}

/// A space as a room's outline and holes.
pub fn space_shapes(space: &Space) -> (Shape, Vec<Shape>) {
    let ring = |r: &Vec<Point>| Shape::polyline(r, true);
    (ring(&space.outer), space.holes.iter().map(ring).collect())
}

/// The tallest house wall touching the room's outline, else the default.
pub fn default_room_height(doc: &Document, room: &Shape) -> f64 {
    let corners = room.vertices();
    walls(doc)
        .filter(|&(a, b, thickness, _)| {
            corners
                .iter()
                .any(|c| nearest_on(a, b, *c).0 <= thickness / 2.0 + 20.0)
        })
        .map(|(_, _, _, h)| h)
        .fold(None, |m: Option<f64>, h| Some(m.map_or(h, |m| m.max(h))))
        .unwrap_or(DEFAULT_ROOM_HEIGHT)
}

/// One wall as a solid: the centreline from `a` to `b` widened to
/// `half` each side and extended by `half` past both ends (so corners close).
#[derive(Clone, Copy, Debug)]
struct Slab {
    a: Point,
    dir: Vec2,
    len: f64,
    half: f64,
}

impl Slab {
    fn new(a: Point, b: Point, half: f64) -> Option<Slab> {
        let len = a.distance(b);
        (len > 1e-6 && half > 0.0).then(|| Slab {
            a,
            dir: (b - a) / len,
            len,
            half,
        })
    }

    fn contains(&self, p: Point, grow: f64) -> bool {
        let v = p - self.a;
        let along = v.dot(self.dir);
        let across = v.cross(self.dir).abs();
        let h = self.half + grow;
        across <= h && along >= -h && along <= self.len + h
    }

    /// The two long faces as (point, unit direction).
    fn faces(&self) -> [(Point, Vec2); 2] {
        let n = Vec2::new(-self.dir.y, self.dir.x) * self.half;
        [(self.a + n, self.dir), (self.a - n, self.dir)]
    }

    fn bounds(&self) -> kurbo::Rect {
        let b = self.a + self.dir * self.len;
        kurbo::Rect::from_points(self.a, b).inflate(self.half * 2.0, self.half * 2.0)
    }
}

/// Raster cell for finding rooms (mm); larger on very big houses.
const FILL_CELL: f64 = 25.0;
const MAX_FILL_CELLS: f64 = 2000.0;

/// The floor enclosed by house walls around `seed`, as a closed polygon on the
/// walls' inside faces; None if `seed` is inside a wall or not enclosed.
pub fn fill_room(doc: &Document, seed: Point) -> Option<Shape> {
    let slabs: Vec<Slab> = walls(doc)
        .filter_map(|(a, b, t, _)| Slab::new(a, b, t / 2.0))
        .collect();
    if slabs.is_empty() || slabs.iter().any(|s| s.contains(seed, 0.0)) {
        return None;
    }
    let bounds = slabs.iter().map(Slab::bounds).reduce(|a, b| a.union(b))?;
    if !bounds.contains(seed) {
        return None;
    }
    let cell = FILL_CELL.max(bounds.width().max(bounds.height()) / MAX_FILL_CELLS);
    let cols = (bounds.width() / cell).ceil() as usize + 2;
    let rows = (bounds.height() / cell).ceil() as usize + 2;
    let origin = Point::new(bounds.x0 - cell, bounds.y0 - cell);
    let centre = |c: usize, r: usize| {
        Point::new(
            origin.x + (c as f64 + 0.5) * cell,
            origin.y + (r as f64 + 0.5) * cell,
        )
    };
    // a wall at least a cell thick on the raster, so thin walls never leak
    let grow = (cell * 0.75 - slabs.iter().map(|s| s.half).fold(f64::MAX, f64::min))
        .max(0.0)
        .min(cell);
    // each wall marks only the cells under it
    let mut blocked = vec![false; rows * cols];
    for s in &slabs {
        let b = s.bounds().inflate(grow, grow);
        let c0 = (((b.x0 - origin.x) / cell).floor().max(0.0) as usize).min(cols - 1);
        let c1 = (((b.x1 - origin.x) / cell).ceil().max(0.0) as usize).min(cols - 1);
        let r0 = (((b.y0 - origin.y) / cell).floor().max(0.0) as usize).min(rows - 1);
        let r1 = (((b.y1 - origin.y) / cell).ceil().max(0.0) as usize).min(rows - 1);
        for r in r0..=r1 {
            for c in c0..=c1 {
                if !blocked[r * cols + c] && s.contains(centre(c, r), grow) {
                    blocked[r * cols + c] = true;
                }
            }
        }
    }
    let sc = ((seed.x - origin.x) / cell) as usize;
    let sr = ((seed.y - origin.y) / cell) as usize;
    if sc >= cols || sr >= rows || blocked[sr * cols + sc] {
        return None;
    }
    let mut filled = vec![false; rows * cols];
    let mut stack = vec![(sc, sr)];
    filled[sr * cols + sc] = true;
    while let Some((c, r)) = stack.pop() {
        if c == 0 || r == 0 || c + 1 == cols || r + 1 == rows {
            return None; // reached the edge: not enclosed
        }
        for (nc, nr) in [(c - 1, r), (c + 1, r), (c, r - 1), (c, r + 1)] {
            let i = nr * cols + nc;
            if !filled[i] && !blocked[i] {
                filled[i] = true;
                stack.push((nc, nr));
            }
        }
    }
    let contour = trace(&filled, cols, rows);
    let pts: Vec<Point> = contour
        .into_iter()
        .map(|(c, r)| Point::new(origin.x + c as f64 * cell, origin.y + r as f64 * cell))
        .collect();
    let rough = simplify_closed(&pts, cell * 1.6);
    let faces: Vec<(Point, Vec2)> = slabs.iter().flat_map(Slab::faces).collect();
    let snapped = snap_to_faces(&rough, &faces, cell * 2.5);
    (snapped.len() >= 3).then(|| Shape::polyline(&snapped, true))
}

/// The outer boundary of the filled cells as grid corner points, in order.
fn trace(filled: &[bool], cols: usize, rows: usize) -> Vec<(usize, usize)> {
    let at = |c: isize, r: isize| {
        c >= 0
            && r >= 0
            && (c as usize) < cols
            && (r as usize) < rows
            && filled[r as usize * cols + c as usize]
    };
    // directed boundary edges with the filled cell on the left (y down):
    // from each grid corner, the next corner
    let mut next: HashMap<(usize, usize), Vec<(usize, usize)>> = HashMap::new();
    for r in 0..rows {
        for c in 0..cols {
            if !filled[r * cols + c] {
                continue;
            }
            let (ci, ri) = (c as isize, r as isize);
            if !at(ci, ri - 1) {
                next.entry((c + 1, r)).or_default().push((c, r));
            }
            if !at(ci, ri + 1) {
                next.entry((c, r + 1)).or_default().push((c + 1, r + 1));
            }
            if !at(ci - 1, ri) {
                next.entry((c, r)).or_default().push((c, r + 1));
            }
            if !at(ci + 1, ri) {
                next.entry((c + 1, r + 1)).or_default().push((c + 1, r));
            }
        }
    }
    // loops; keep the one enclosing the most area (the outer boundary)
    let mut best: Vec<(usize, usize)> = Vec::new();
    let mut best_area = 0.0;
    let mut keys: Vec<_> = next.keys().copied().collect();
    keys.sort_unstable();
    for start in keys {
        if next.get(&start).is_none_or(Vec::is_empty) {
            continue;
        }
        let mut lp = vec![start];
        let mut cur = start;
        while let Some(n) = next.get_mut(&cur).and_then(Vec::pop) {
            if n == start {
                break;
            }
            lp.push(n);
            cur = n;
        }
        let area = lp
            .iter()
            .zip(lp.iter().cycle().skip(1))
            .map(|(a, b)| a.0 as f64 * b.1 as f64 - b.0 as f64 * a.1 as f64)
            .sum::<f64>()
            .abs()
            / 2.0;
        if area > best_area {
            best_area = area;
            best = lp;
        }
    }
    best
}

fn line_distance(a: Point, b: Point, p: Point) -> f64 {
    nearest_on(a, b, p).0
}

/// Douglas–Peucker on a closed ring.
fn simplify_closed(pts: &[Point], tol: f64) -> Vec<Point> {
    if pts.len() < 4 {
        return pts.to_vec();
    }
    // split at the point farthest from the first
    let far = (0..pts.len())
        .max_by(|&i, &j| pts[0].distance(pts[i]).total_cmp(&pts[0].distance(pts[j])))
        .unwrap_or(0);
    let mut ring: Vec<Point> = pts.to_vec();
    ring.push(pts[0]);
    let mut out = dp(&ring[..=far], tol);
    out.pop();
    out.extend(dp(&ring[far..], tol));
    out.pop();
    out
}

fn dp(pts: &[Point], tol: f64) -> Vec<Point> {
    if pts.len() < 3 {
        return pts.to_vec();
    }
    let (a, b) = (pts[0], pts[pts.len() - 1]);
    let (i, d) = pts[1..pts.len() - 1]
        .iter()
        .enumerate()
        .map(|(i, p)| (i + 1, line_distance(a, b, *p)))
        .fold((0, -1.0), |m, x| if x.1 > m.1 { x } else { m });
    if d <= tol {
        return vec![a, b];
    }
    let mut left = dp(&pts[..=i], tol);
    left.pop();
    left.extend(dp(&pts[i..], tol));
    left
}

/// Replace each rough edge with the wall face it runs along (if any), then
/// take corners where consecutive faces meet.
fn snap_to_faces(rough: &[Point], faces: &[(Point, Vec2)], reach: f64) -> Vec<Point> {
    let n = rough.len();
    if n < 3 {
        return rough.to_vec();
    }
    // a line (point, unit dir) for each edge
    let lines: Vec<(Point, Vec2)> = (0..n)
        .map(|i| {
            let (a, b) = (rough[i], rough[(i + 1) % n]);
            let d = b - a;
            let len = d.hypot().max(1e-9);
            let dir = d / len;
            let mid = a.midpoint(b);
            faces
                .iter()
                .filter(|(_, fd)| fd.cross(dir).abs() < 0.17) // within ~10°
                .map(|(fp, fd)| ((mid - *fp).cross(*fd).abs(), (*fp, *fd)))
                .filter(|(dist, _)| *dist <= reach)
                .min_by(|x, y| x.0.total_cmp(&y.0))
                .map_or((a, dir), |(_, f)| f)
        })
        .collect();
    // merge neighbours that are the same line
    let same = |x: &(Point, Vec2), y: &(Point, Vec2)| {
        x.1.cross(y.1).abs() < 1e-6 && (y.0 - x.0).cross(x.1).abs() < 1.0
    };
    let mut merged: Vec<(Point, Vec2)> = Vec::new();
    for l in lines {
        if merged.last().is_none_or(|m| !same(m, &l)) {
            merged.push(l);
        }
    }
    while merged.len() > 1 && same(&merged[0], &merged[merged.len() - 1]) {
        merged.pop();
    }
    let m = merged.len();
    if m < 3 {
        return Vec::new();
    }
    (0..m)
        .filter_map(|i| {
            let (p1, d1) = merged[(i + m - 1) % m];
            let (p2, d2) = merged[i];
            let den = d1.cross(d2);
            if den.abs() < 1e-9 {
                return None;
            }
            let t = (p2 - p1).cross(d2) / den;
            Some(p1 + d1 * t)
        })
        .collect()
}

/// An opening slid along its wall by the along-wall part of `delta` (kept
/// clear of its corners). Unchanged if its wall is gone.
pub fn slide_opening(doc: &Document, kind: &ObjectKind, delta: Vec2) -> ObjectKind {
    let mut out = kind.clone();
    if let ObjectKind::Opening { on, width, .. } = &mut out
        && let Some(w) = wall_frame(doc, on.wall)
        && let Some(new) = fit_on_wall(doc, on.wall, on.at + delta.dot(w.dir), *width)
    {
        on.at = new;
    }
    out
}

/// Openings that `after` adds or changes, checked against their walls: each
/// is pushed back inside its wall (the returned commands), or `None` when
/// one can't fit at all.
pub fn check_openings(before: &Document, after: &Document) -> Option<Vec<Command>> {
    let mut out = Vec::new();
    for o in &after.objects {
        let ObjectKind::Opening { on, width, .. } = &o.kind else {
            continue;
        };
        if before
            .objects
            .iter()
            .any(|b| b.id == o.id && b.kind == o.kind)
        {
            continue;
        }
        let new_at = clamp_at(wall_frame(after, on.wall)?.len, on.at, *width)?;
        if new_at != on.at {
            let mut fixed = o.clone();
            if let ObjectKind::Opening { on, .. } = &mut fixed.kind {
                on.at = new_at;
            }
            out.push(Command::Replace { object: fixed });
        }
    }
    Some(out)
}

/// The commands that must follow a change from `before` to `after` so the
/// house stays consistent: openings pushed back inside (or removed from) their
/// walls, and rooms that follow their walls filled again. Empty when no
/// house wall changed.
pub fn follow_ups(before: &Document, after: &Document) -> Vec<Command> {
    fn wall_map(d: &Document) -> HashMap<ObjectId, &ObjectKind> {
        d.objects
            .iter()
            .filter(|o| matches!(o.kind, ObjectKind::Wall { .. }))
            .map(|o| (o.id, &o.kind))
            .collect()
    }
    if wall_map(before) == wall_map(after) {
        return Vec::new();
    }
    let mut out = Vec::new();
    for o in &after.objects {
        match &o.kind {
            ObjectKind::Opening { on, width, .. } => {
                let fit = wall_frame(after, on.wall).and_then(|w| clamp_at(w.len, on.at, *width));
                match fit {
                    None => out.push(Command::Delete { id: o.id }),
                    Some(new_at) if new_at != on.at => {
                        let mut moved = o.clone();
                        if let ObjectKind::Opening { on, .. } = &mut moved.kind {
                            on.at = new_at;
                        }
                        out.push(Command::Replace { object: moved });
                    }
                    Some(_) => {}
                }
            }
            ObjectKind::Room {
                shape,
                seed: Some(seed),
                ..
            } => {
                if let Some(new) = fill_room(after, *seed).filter(|n| n != shape) {
                    let mut refilled = o.clone();
                    if let ObjectKind::Room { shape, .. } = &mut refilled.kind {
                        *shape = new;
                    }
                    out.push(Command::Replace { object: refilled });
                }
            }
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use loma_core::model::{DoorStyle, FloorFinish, Object, OpeningKind};

    /// Walls along `points` (and back to the first when `closed`).
    fn run_of(points: &[(f64, f64)], closed: bool, thickness: f64) -> Vec<ObjectKind> {
        let n = points.len();
        (0..if closed { n } else { n - 1 })
            .map(|i| {
                let (a, b) = (points[i], points[(i + 1) % n]);
                ObjectKind::Wall {
                    start: Point::new(a.0, a.1),
                    end: Point::new(b.0, b.1),
                    thickness,
                    height: 2500.,
                }
            })
            .collect()
    }

    fn wall(a: (f64, f64), b: (f64, f64), thickness: f64) -> ObjectKind {
        run_of(&[a, b], false, thickness).remove(0)
    }

    fn add(d: &mut Document, kind: ObjectKind) -> ObjectId {
        let o = Object::new("x", kind, d.layers[0].id);
        let id = o.id;
        let index = d.objects.len();
        d.apply(Command::Insert { object: o, index }, 0).unwrap();
        id
    }

    fn add_all(d: &mut Document, kinds: Vec<ObjectKind>) -> Vec<ObjectId> {
        kinds.into_iter().map(|k| add(d, k)).collect()
    }

    fn outer() -> Vec<ObjectKind> {
        run_of(
            &[(0., 0.), (5000., 0.), (5000., 4000.), (0., 4000.)],
            true,
            300.,
        )
    }

    fn interior(x: f64) -> ObjectKind {
        wall((x, 150.), (x, 3850.), 100.)
    }

    fn near(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol
    }

    fn assert_rect(shape: &Shape, x0: f64, y0: f64, x1: f64, y1: f64) {
        let v = shape.vertices();
        assert_eq!(v.len(), 4, "{v:?}");
        for p in v {
            assert!(
                (near(p.x, x0, 10.) || near(p.x, x1, 10.))
                    && (near(p.y, y0, 10.) || near(p.y, y1, 10.)),
                "{p:?} not a corner of ({x0},{y0})-({x1},{y1})"
            );
        }
        let want = (x1 - x0) * (y1 - y0);
        assert!(
            near(room_area(shape, &[]), want, want * 0.005),
            "{} vs {want}",
            room_area(shape, &[])
        );
    }

    #[test]
    fn fills_a_room_to_the_inside_faces() {
        let mut d = Document::new("g", 0);
        add_all(&mut d, outer());
        let r = fill_room(&d, Point::new(2500., 2000.)).unwrap();
        assert!(r.closed);
        assert_rect(&r, 150., 150., 4850., 3850.);
    }

    #[test]
    fn an_interior_wall_splits_the_room() {
        let mut d = Document::new("g", 0);
        add_all(&mut d, outer());
        add(&mut d, interior(2500.));
        assert_rect(
            &fill_room(&d, Point::new(1000., 2000.)).unwrap(),
            150.,
            150.,
            2450.,
            3850.,
        );
        assert_rect(
            &fill_room(&d, Point::new(4000., 2000.)).unwrap(),
            2550.,
            150.,
            4850.,
            3850.,
        );
    }

    #[test]
    fn an_interior_wall_drawn_to_the_outer_centreline_still_splits_cleanly() {
        let mut d = Document::new("g", 0);
        add_all(&mut d, outer());
        add(&mut d, wall((2000., 0.), (2000., 4000.), 100.));
        add(&mut d, wall((2050., 2000.), (5000., 2000.), 100.));
        assert_rect(
            &fill_room(&d, Point::new(1000., 2000.)).unwrap(),
            150.,
            150.,
            1950.,
            3850.,
        );
        assert_rect(
            &fill_room(&d, Point::new(3000., 1000.)).unwrap(),
            2050.,
            150.,
            4850.,
            1950.,
        );
        assert_rect(
            &fill_room(&d, Point::new(3000., 3000.)).unwrap(),
            2050.,
            2050.,
            4850.,
            3850.,
        );
    }

    #[test]
    fn open_walls_dont_make_a_room() {
        let mut d = Document::new("g", 0);
        add_all(
            &mut d,
            run_of(
                &[(0., 0.), (5000., 0.), (5000., 4000.), (0., 4000.)],
                false,
                300.,
            ),
        );
        assert_eq!(fill_room(&d, Point::new(2500., 2000.)), None);
        assert_eq!(fill_room(&Document::new("g", 0), Point::ZERO), None);
        // inside the wall itself
        let mut d = Document::new("g", 0);
        add_all(&mut d, outer());
        assert_eq!(fill_room(&d, Point::new(0., 2000.)), None);
    }

    #[test]
    fn a_slanted_wall_room_is_exact() {
        // a triangle room
        let mut d = Document::new("g", 0);
        add_all(
            &mut d,
            run_of(&[(0., 0.), (6000., 0.), (0., 6000.)], true, 200.),
        );
        let r = fill_room(&d, Point::new(1500., 1500.)).unwrap();
        assert_eq!(r.vertices().len(), 3, "{:?}", r.vertices());
        // inner triangle: legs offset by 100, hypotenuse by 100
        let leg = 6000. - 100. - 100. - 100. * std::f64::consts::SQRT_2;
        let want = leg * leg / 2.0;
        assert!(
            near(room_area(&r, &[]), want, want * 0.005),
            "{} vs {want}",
            room_area(&r, &[])
        );
    }

    #[test]
    fn place_on_wall_stays_on_one_wall() {
        let mut d = Document::new("g", 0);
        let w = add_all(&mut d, outer());
        // near the top-right corner, on the top wall
        let on = place_on_wall(&d, Point::new(4950., 50.), 800.).unwrap();
        assert_eq!(on.wall, w[0]);
        assert_eq!(on.at, 4450.); // clear of the corner wall (half its 300 mm)
        assert_eq!(place_on_wall(&d, Point::new(2500., 2000.), 800.), None);
    }

    fn door(wall: ObjectId, at: f64, width: f64) -> ObjectKind {
        ObjectKind::Opening {
            on: WallAnchor { wall, at },
            width,
            kind: OpeningKind::Door {
                style: DoorStyle::Single,
                height: 2100.,
                flip_hinge: false,
                flip_side: false,
            },
        }
    }

    fn room(d: &Document, seed: Option<Point>, at: Point) -> ObjectKind {
        ObjectKind::Room {
            shape: fill_room(d, at).unwrap(),
            holes: vec![],
            floor: FloorFinish::Wood,
            height: 2500.,
            seed,
        }
    }

    fn kind_of(d: &Document, id: ObjectId) -> &ObjectKind {
        &d.objects.iter().find(|o| o.id == id).unwrap().kind
    }

    fn run(d: &mut Document, cmds: Vec<Command>) {
        for c in cmds {
            d.apply(c, 0).unwrap();
        }
    }

    #[test]
    fn moving_an_interior_wall_refills_rooms_and_carries_its_door() {
        let mut d = Document::new("g", 0);
        add_all(&mut d, outer());
        let iw = add(&mut d, interior(2500.));
        let dr = add(&mut d, door(iw, 1000., 800.));
        let k = room(&d, Some(Point::new(1000., 2000.)), Point::new(1000., 2000.));
        let left = add(&mut d, k);
        let k = room(&d, Some(Point::new(4000., 2000.)), Point::new(4000., 2000.));
        let right = add(&mut d, k);
        let k = room(&d, None, Point::new(1000., 2000.));
        let fixed = add(&mut d, k);
        let before = d.clone();
        let mut moved = d.objects.iter().find(|o| o.id == iw).unwrap().clone();
        moved.kind = interior(3000.);
        d.apply(Command::Replace { object: moved }, 0).unwrap();
        let ups = follow_ups(&before, &d);
        run(&mut d, ups);
        let area = |id| match kind_of(&d, id) {
            ObjectKind::Room { shape, holes, .. } => room_area(shape, holes),
            _ => unreachable!(),
        };
        assert!(near(area(left), 2800. * 3700., 2800. * 3700. * 0.005));
        assert!(near(area(right), 1800. * 3700., 1800. * 3700. * 0.005));
        assert!(near(area(fixed), 2300. * 3700., 2300. * 3700. * 0.005));
        assert!(matches!(kind_of(&d, dr), ObjectKind::Opening { on, .. } if on.at == 1000.));
        // nothing changed → nothing follows
        assert!(follow_ups(&d, &d.clone()).is_empty());
    }

    #[test]
    fn shortening_a_wall_pushes_or_removes_openings() {
        let mut d = Document::new("g", 0);
        let w = add(&mut d, wall((0., 0.), (4000., 0.), 200.));
        let a = add(&mut d, door(w, 3000., 800.));
        let b = add(&mut d, door(w, 500., 1200.));
        let before = d.clone();
        let mut o = d.objects[0].clone();
        o.kind = wall((0., 0.), (1000., 0.), 200.);
        d.apply(Command::Replace { object: o }, 0).unwrap();
        let ups = follow_ups(&before, &d);
        run(&mut d, ups);
        assert!(matches!(kind_of(&d, a), ObjectKind::Opening { on, .. } if on.at == 600.));
        assert!(!d.objects.iter().any(|o| o.id == b));
    }

    #[test]
    fn deleting_a_wall_removes_its_openings() {
        let mut d = Document::new("g", 0);
        let w = add(&mut d, wall((0., 0.), (4000., 0.), 200.));
        add(&mut d, door(w, 1000., 800.));
        let before = d.clone();
        d.apply(Command::Delete { id: w }, 0).unwrap();
        let ups = follow_ups(&before, &d);
        run(&mut d, ups);
        assert!(d.objects.is_empty());
    }

    #[test]
    fn room_height_comes_from_its_walls() {
        let mut d = Document::new("g", 0);
        let r = fill_room(
            &{
                let mut t = Document::new("g", 0);
                add_all(&mut t, outer());
                t
            },
            Point::new(2500., 2000.),
        )
        .unwrap();
        assert_eq!(default_room_height(&d, &r), 2500.);
        let mut tall = outer();
        for w in &mut tall {
            if let ObjectKind::Wall { height, .. } = w {
                *height = 2700.;
            }
        }
        add_all(&mut d, tall);
        add(&mut d, wall((9000., 0.), (9000., 4000.), 100.));
        assert_eq!(default_room_height(&d, &r), 2700.);
    }

    #[test]
    fn a_door_at_a_corner_stays_clear_of_the_other_wall() {
        let mut d = Document::new("g", 0);
        add_all(&mut d, outer());
        // the corner's other wall takes 150 mm of the centreline
        let on = place_on_wall(&d, Point::new(30., 30.), 800.).unwrap();
        assert_eq!((on.wall, on.at), (d.objects[0].id, 550.));
        let on = place_on_wall(&d, Point::new(4990., 10.), 800.).unwrap();
        assert_eq!((on.wall, on.at), (d.objects[0].id, 4450.));
        // an open wall's free end needs no margin
        let mut d = Document::new("g", 0);
        add(&mut d, wall((0., 0.), (4000., 0.), 300.));
        assert_eq!(
            place_on_wall(&d, Point::new(10., 0.), 800.).unwrap().at,
            400.
        );
    }

    #[test]
    fn filling_a_room_in_a_big_plan_is_quick() {
        let mut d = Document::new("g", 0);
        add_all(&mut d, outer());
        // a long garden wall far away and many short walls make a 60 m extent
        add(&mut d, wall((0., 50_000.), (60_000., 50_000.), 200.));
        for i in 0..80 {
            let x = 10_000. + i as f64 * 600.;
            add(&mut d, wall((x, 20_000.), (x, 21_000.), 100.));
        }
        let t = std::time::Instant::now();
        assert!(fill_room(&d, Point::new(2500., 2000.)).is_some());
        let ms = t.elapsed().as_millis();
        assert!(ms < 1500, "took {ms} ms");
    }
}
