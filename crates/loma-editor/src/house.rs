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

/// How far `p` is from a wall's face (0 inside it); None for other kinds.
pub(crate) fn wall_distance(kind: &ObjectKind, p: Point) -> Option<f64> {
    match *kind {
        ObjectKind::Wall {
            start,
            end,
            thickness,
            ..
        } => Some((nearest_on(start, end, p).0 - thickness / 2.0).max(0.0)),
        _ => None,
    }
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

/// True when no house wall was added, changed or removed.
pub(crate) fn same_walls(before: &Document, after: &Document) -> bool {
    fn wall_map(d: &Document) -> HashMap<ObjectId, &ObjectKind> {
        d.objects
            .iter()
            .filter(|o| matches!(o.kind, ObjectKind::Wall { .. }))
            .map(|o| (o.id, &o.kind))
            .collect()
    }
    wall_map(before) == wall_map(after)
}

/// The commands that must follow a change from `before` to `after` so the
/// house stays consistent: openings pushed back inside (or removed from) their
/// walls. Empty when no house wall changed. (Rooms: see `rooms::follow`.)
pub fn follow_ups(before: &Document, after: &Document) -> Vec<Command> {
    if same_walls(before, after) {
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

    /// The outline of the space at `p`.
    fn filled(d: &Document, p: Point) -> Option<Shape> {
        crate::rooms::space_at(d, p).map(|s| space_shapes(&s).0)
    }

    fn near(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol
    }

    fn assert_rect(shape: &Shape, x0: f64, y0: f64, x1: f64, y1: f64) {
        let v = shape.vertices();
        assert_eq!(v.len(), 4, "{v:?}");
        for p in v {
            assert!(
                (near(p.x, x0, 0.1) || near(p.x, x1, 0.1))
                    && (near(p.y, y0, 0.1) || near(p.y, y1, 0.1)),
                "{p:?} not a corner of ({x0},{y0})-({x1},{y1})"
            );
        }
        let want = (x1 - x0) * (y1 - y0);
        assert!(
            near(room_area(shape, &[]), want, 100.),
            "{} vs {want}",
            room_area(shape, &[])
        );
    }

    #[test]
    fn fills_a_room_to_the_inside_faces() {
        let mut d = Document::new("g", 0);
        add_all(&mut d, outer());
        let r = filled(&d, Point::new(2500., 2000.)).unwrap();
        assert!(r.closed);
        assert_rect(&r, 150., 150., 4850., 3850.);
    }

    #[test]
    fn an_interior_wall_splits_the_room() {
        let mut d = Document::new("g", 0);
        add_all(&mut d, outer());
        add(&mut d, interior(2500.));
        assert_rect(
            &filled(&d, Point::new(1000., 2000.)).unwrap(),
            150.,
            150.,
            2450.,
            3850.,
        );
        assert_rect(
            &filled(&d, Point::new(4000., 2000.)).unwrap(),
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
            &filled(&d, Point::new(1000., 2000.)).unwrap(),
            150.,
            150.,
            1950.,
            3850.,
        );
        assert_rect(
            &filled(&d, Point::new(3000., 1000.)).unwrap(),
            2050.,
            150.,
            4850.,
            1950.,
        );
        assert_rect(
            &filled(&d, Point::new(3000., 3000.)).unwrap(),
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
        assert_eq!(filled(&d, Point::new(2500., 2000.)), None);
        assert_eq!(filled(&Document::new("g", 0), Point::ZERO), None);
        // inside the wall itself
        let mut d = Document::new("g", 0);
        add_all(&mut d, outer());
        assert_eq!(filled(&d, Point::new(0., 2000.)), None);
    }

    #[test]
    fn a_slanted_wall_room_is_exact() {
        // a triangle room
        let mut d = Document::new("g", 0);
        add_all(
            &mut d,
            run_of(&[(0., 0.), (6000., 0.), (0., 6000.)], true, 200.),
        );
        let r = filled(&d, Point::new(1500., 1500.)).unwrap();
        assert_eq!(r.vertices().len(), 3, "{:?}", r.vertices());
        // inner triangle: legs offset by 100, hypotenuse by 100
        let leg = 6000. - 100. - 100. - 100. * std::f64::consts::SQRT_2;
        let want = leg * leg / 2.0;
        assert!(
            near(room_area(&r, &[]), want, 100.),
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
            shape: filled(d, at).unwrap(),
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
        let mut ups = follow_ups(&before, &d);
        ups.extend(crate::rooms::follow(&before, &d).commands);
        run(&mut d, ups);
        let area = |id| match kind_of(&d, id) {
            ObjectKind::Room { shape, holes, .. } => room_area(shape, holes),
            _ => unreachable!(),
        };
        assert!(near(area(left), 2800. * 3700., 100.));
        assert!(near(area(right), 1800. * 3700., 100.));
        assert!(near(area(fixed), 2300. * 3700., 100.));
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
        let r = filled(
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
        assert!(filled(&d, Point::new(2500., 2000.)).is_some());
        let ms = t.elapsed().as_millis();
        assert!(ms < 1500, "took {ms} ms");
    }
}
