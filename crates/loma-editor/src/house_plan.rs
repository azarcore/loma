//! The house on the plan: solid walls with gaps for doors and windows, door
//! swings and window marks, tinted rooms with name and area, furniture symbols.

use std::collections::HashMap;

use kurbo::{Affine, BezPath, Ellipse, Line, Shape as _, Vec2};
use loma_core::geometry::{Point, Shape, Space, WallOutline};
use loma_core::model::{Color, Document, FloorFinish, Object, ObjectId, ObjectKind, OpeningKind};
use loma_core::query::{clamp_at, opening_span, room_floor, stairs_of};
use loma_core::units::format_area;

use crate::catalog::{FurnitureSymbol, furniture_def};
use crate::house::{floor_color, room_area};
use crate::plan_labels::text_width;
use crate::render::{RenderItem, RenderShape, furniture_marks};

const WALL_INK: Color = Color(58, 60, 56, 255);
const FURNITURE_FILL: Color = Color(250, 248, 242, 255);
const FURNITURE_EDGE: Color = Color(96, 98, 92, 255);
const OPENING_INK: Color = Color(58, 60, 56, 255);
const THRESHOLD: Color = Color(232, 226, 214, 255);
const GLASS: Color = Color(214, 230, 236, 255);

fn floor_class(f: FloorFinish) -> &'static str {
    match f {
        FloorFinish::Wood => "room floor-wood",
        FloorFinish::Tile => "room floor-tile",
        FloorFinish::Carpet => "room floor-carpet",
        FloorFinish::Stone => "room floor-stone",
        FloorFinish::Concrete => "room floor-concrete",
        FloorFinish::Other => "room floor-other",
    }
}

fn item(
    o: &Object,
    shape: RenderShape,
    fill: Option<Color>,
    stroke: Option<Color>,
    selected: bool,
    class: &'static str,
) -> RenderItem {
    RenderItem {
        id: o.id,
        shape,
        fill,
        stroke,
        stroke_width: None,
        selected,
        class,
        faded: false,
    }
}

fn path(p: &BezPath, closed: bool) -> RenderShape {
    RenderShape::Path {
        d: p.to_svg(),
        closed,
    }
}

/// The stretches (mm from its start) of a wall `len` long taken by its doors
/// and windows.
fn gaps(doc: &Document, wall: ObjectId, len: f64) -> Vec<(f64, f64)> {
    let mut g: Vec<(f64, f64)> = doc
        .objects
        .iter()
        .filter_map(|o| match &o.kind {
            ObjectKind::Opening { on, width, .. } if on.wall == wall => {
                clamp_at(len, on.at, *width).map(|c| (c - width / 2.0, c + width / 2.0))
            }
            _ => None,
        })
        .collect();
    g.sort_by(|x, y| x.0.total_cmp(&y.0));
    g
}

/// Centre of mass of a polygon (None if it has no area).
pub(crate) fn centroid(pts: &[Point]) -> Option<Point> {
    let n = pts.len();
    let (mut a, mut cx, mut cy) = (0.0, 0.0, 0.0);
    for i in 0..n {
        let (p, q) = (pts[i], pts[(i + 1) % n]);
        let k = p.x * q.y - q.x * p.y;
        a += k;
        cx += (p.x + q.x) * k;
        cy += (p.y + q.y) * k;
    }
    (a.abs() > 1e-9).then(|| Point::new(cx / (3.0 * a), cy / (3.0 * a)))
}

/// Where a text reaching `half` to each side goes on a floor: the middle, or
/// the nearest spot where no wall runs through it. The middle if there's none.
fn text_spot(floor: &Space, half: Vec2) -> Point {
    let edges: Vec<(Point, Point)> = std::iter::once(&floor.outer)
        .chain(&floor.holes)
        .flat_map(|r| r.iter().copied().zip(r.iter().copied().cycle().skip(1)))
        .collect();
    let clear = |at: Point| {
        floor.contains(at) && !(edges.iter()).any(|&(a, b)| crosses_box(a - at, b - at, half))
    };
    let middle = floor.inside_point();
    if clear(middle) {
        return middle;
    }
    let b = Shape::polyline(&floor.outer, true).bounding_box();
    let step = Vec2::new(b.width(), b.height()) / 24.0;
    let mut spots: Vec<Point> = (-24..=24)
        .flat_map(|i| (-24..=24).map(move |j| (f64::from(i), f64::from(j))))
        .map(|(i, j)| middle + Vec2::new(i * step.x, j * step.y))
        .filter(|p| b.contains(*p))
        .collect();
    spots.sort_by(|p, q| (p.distance_squared(middle)).total_cmp(&q.distance_squared(middle)));
    spots.into_iter().find(|p| clear(*p)).unwrap_or(middle)
}

/// True when the line from `a` to `b` passes through the box reaching `half`
/// to each side of the origin.
fn crosses_box(a: Vec2, b: Vec2, half: Vec2) -> bool {
    let d = b - a;
    let (mut from, mut to) = (0.0_f64, 1.0_f64);
    for (a, d, half) in [(a.x, d.x, half.x), (a.y, d.y, half.y)] {
        if d.abs() < 1e-9 {
            if a.abs() >= half {
                return false;
            }
        } else {
            let (p, q) = ((-half - a) / d, (half - a) / d);
            from = from.max(p.min(q));
            to = to.min(p.max(q));
        }
    }
    from < to
}

/// A room's name and its area: where, what and how big (mm). It is written on
/// what `wells` leave of it, beside the stairs that stand on it.
pub(crate) fn room_texts(
    doc: &Document,
    room: &Object,
    wells: &[Vec<Point>],
) -> [(Point, String, f64); 2] {
    let (name, kind) = (room.name.as_str(), &room.kind);
    let ObjectKind::Room { shape, holes, .. } = kind else {
        unreachable!("only rooms have a floor to write on")
    };
    let b = shape.bounding_box();
    let size = (b.width().min(b.height()) * 0.07).clamp(120.0, 320.0);
    let left = room_floor(kind, wells);
    let area = left.as_ref().map_or_else(
        || room_area(shape, holes),
        |left| left.iter().map(Space::area).sum(),
    );
    let area = format_area(area, doc.units);
    let mut covered = wells.to_vec();
    covered.extend(
        (doc.objects.iter())
            .filter(|o| o.storey == room.storey)
            .filter(|o| doc.layer(o.layer).is_some_and(|l| l.visible))
            .filter_map(|o| Some(stairs_of(doc, o)?.outline)),
    );
    // the largest part is the first; stairs all over it hide the text anyway
    let largest = room_floor(kind, &covered)
        .and_then(|clear| clear.into_iter().next())
        .or_else(|| left.and_then(|left| left.into_iter().next()));
    let floor = largest.unwrap_or_else(|| Space {
        outer: shape.flatten(10.0),
        holes: holes.iter().map(|h| h.flatten(10.0)).collect(),
    });
    let half = Vec2::new(
        text_width(name, size).max(text_width(&area, size * 0.8)) / 2.0,
        size * 1.1,
    );
    let at = text_spot(&floor, half);
    [
        (Point::new(at.x, at.y - size * 0.6), name.to_string(), size),
        (Point::new(at.x, at.y + size * 0.7), area, size * 0.8),
    ]
}

/// An outline and its holes as one path. The holes wind the other way round,
/// so filling it leaves them empty.
fn with_holes(shape: &Shape, holes: &[Shape]) -> BezPath {
    let mut path = shape.to_bez_path();
    // the path's own area is signed by its direction; `Shape::area` isn't
    let way = path.area();
    for h in holes {
        let hole = h.to_bez_path();
        path.extend(if hole.area() * way > 0.0 {
            hole.reverse_subpaths()
        } else {
            hole
        });
    }
    path
}

/// The plan items for a house object (openings are drawn by `opening_items`).
/// `wells` are where stairs come up from the floor below, `walls` the outlines
/// of every wall in `doc`.
pub(crate) fn items(
    doc: &Document,
    wells: &[Vec<Point>],
    walls: &HashMap<ObjectId, WallOutline>,
    o: &Object,
    selected: bool,
) -> Vec<RenderItem> {
    match &o.kind {
        ObjectKind::Wall { start, end, .. } => {
            let mut p = BezPath::new();
            if let Some(w) = walls.get(&o.id) {
                // its joins at both ends, the gaps of doors and windows left open
                let mut from = f64::NEG_INFINITY;
                let last = (f64::INFINITY, f64::INFINITY);
                for (g0, g1) in gaps(doc, o.id, start.distance(*end))
                    .into_iter()
                    .chain([last])
                {
                    if g0 > from {
                        let piece = w.slice(from, g0);
                        for (i, q) in piece.iter().enumerate() {
                            if i == 0 { p.move_to(*q) } else { p.line_to(*q) }
                        }
                        if !piece.is_empty() {
                            p.close_path();
                        }
                    }
                    from = from.max(g1);
                }
            }
            vec![item(
                o,
                path(&p, true),
                o.style.fill.or(Some(WALL_INK)),
                None,
                selected,
                "house-wall",
            )]
        }
        ObjectKind::Room {
            shape,
            holes,
            floor,
            ..
        } => {
            let fill = o.style.fill.or(Some(floor_color(*floor)));
            let d = match room_floor(&o.kind, wells) {
                None => with_holes(shape, holes),
                Some(left) => (left.iter())
                    .flat_map(|s| {
                        let ring = |r: &Vec<Point>| Shape::polyline(r, true);
                        let holes: Vec<_> = s.holes.iter().map(ring).collect();
                        with_holes(&ring(&s.outer), &holes)
                    })
                    .collect(),
            };
            let mut out = vec![item(
                o,
                RenderShape::Path {
                    d: d.to_svg(),
                    closed: true,
                },
                fill,
                None,
                selected,
                floor_class(*floor),
            )];
            for ((at, text, size), class) in room_texts(doc, o, wells)
                .into_iter()
                .zip(["room-name", "room-area"])
            {
                out.push(item(
                    o,
                    RenderShape::Text { at, text, size },
                    None,
                    None,
                    false,
                    class,
                ));
            }
            out
        }
        ObjectKind::Furniture { catalog_id, .. } => {
            let symbol = furniture_def(catalog_id).map_or(FurnitureSymbol::Other, |f| f.symbol);
            let corners = o.kind.furniture_corners().unwrap_or_default();
            let outline = if symbol == FurnitureSymbol::RoundTable {
                let ObjectKind::Furniture {
                    center,
                    width,
                    depth,
                    rotation,
                    ..
                } = &o.kind
                else {
                    unreachable!()
                };
                let e = Ellipse::new(Point::ZERO, Vec2::new(width / 2.0, depth / 2.0), 0.0)
                    .to_path(0.5);
                Affine::translate(center.to_vec2()) * Affine::rotate(rotation.to_radians()) * e
            } else {
                let mut p = BezPath::new();
                p.move_to(corners[0]);
                for c in &corners[1..] {
                    p.line_to(*c);
                }
                p.close_path();
                p
            };
            let mut out = vec![item(
                o,
                path(&outline, true),
                o.style.fill.or(Some(FURNITURE_FILL)),
                Some(FURNITURE_EDGE),
                selected,
                "furniture",
            )];
            let marks = furniture_marks(&o.kind, symbol);
            if !marks.is_empty() {
                out.push(item(
                    o,
                    RenderShape::Path {
                        d: marks,
                        closed: false,
                    },
                    None,
                    Some(FURNITURE_EDGE),
                    false,
                    "furniture-marks",
                ));
            }
            out
        }
        _ => Vec::new(),
    }
}

/// A door's swing (or slide) or a window's marks across its wall.
pub(crate) fn opening_items(doc: &Document, o: &Object, selected: bool) -> Vec<RenderItem> {
    let ObjectKind::Opening { kind, .. } = &o.kind else {
        return Vec::new();
    };
    let Some(sp) = opening_span(doc, &o.kind) else {
        return Vec::new();
    };
    let (a, b, dir, t) = (sp.a, sp.b, sp.dir, sp.thickness);
    let n = Vec2::new(-dir.y, dir.x);
    let width = a.distance(b);
    let mut p = BezPath::new();
    let mut seg = |from: Point, to: Point| p.extend(Line::new(from, to).path_elements(0.1));
    match kind {
        OpeningKind::Window { .. } => {
            for k in [-0.5, 0.0, 0.5] {
                seg(a + n * (t * k), b + n * (t * k));
            }
            seg(a + n * (t / 2.0), a - n * (t / 2.0));
            seg(b + n * (t / 2.0), b - n * (t / 2.0));
        }
        OpeningKind::Door {
            style,
            flip_hinge,
            flip_side,
            ..
        } => {
            let side = if *flip_side { -n } else { n };
            let (hinge, other) = if *flip_hinge { (b, a) } else { (a, b) };
            let face = side * (t / 2.0);
            let leaf = |p: &mut BezPath, hinge: Point, toward: Point, w: f64| {
                let h = hinge + face;
                let tip = h + side * w;
                p.move_to(h);
                p.line_to(tip);
                // the swing: a quarter circle from the open leaf back to the jamb
                let start = (tip - h).atan2();
                let end = (toward + face - h).atan2();
                let mut sweep = end - start;
                while sweep > std::f64::consts::PI {
                    sweep -= std::f64::consts::TAU;
                }
                while sweep < -std::f64::consts::PI {
                    sweep += std::f64::consts::TAU;
                }
                let arc = kurbo::Arc::new(h, Vec2::new(w, w), start, sweep, 0.0);
                p.move_to(tip);
                arc.to_cubic_beziers(0.1, |c1, c2, e| p.curve_to(c1, c2, e));
            };
            match style {
                loma_core::model::DoorStyle::Single => leaf(&mut p, hinge, other, width),
                loma_core::model::DoorStyle::Double => {
                    let mid = a.midpoint(b);
                    leaf(&mut p, a, mid, width / 2.0);
                    leaf(&mut p, b, mid, width / 2.0);
                }
                loma_core::model::DoorStyle::Sliding => {
                    let k = width * 0.55;
                    seg(a + n * (t / 6.0), a + dir * k + n * (t / 6.0));
                    seg(b - n * (t / 6.0), b - dir * k - n * (t / 6.0));
                }
            }
        }
    }
    // a threshold (door) or glass (window) across the wall, then the marks
    let mut pane = BezPath::new();
    let h = n * (t / 2.0);
    pane.move_to(a + h);
    pane.line_to(b + h);
    pane.line_to(b - h);
    pane.line_to(a - h);
    pane.close_path();
    let pane_fill = match kind {
        OpeningKind::Door { .. } => THRESHOLD,
        OpeningKind::Window { .. } => GLASS,
    };
    vec![
        item(
            o,
            path(&pane, true),
            Some(pane_fill),
            None,
            false,
            "opening-pane",
        ),
        item(
            o,
            path(&p, false),
            None,
            Some(OPENING_INK),
            selected,
            "opening",
        ),
    ]
}

#[cfg(test)]
mod tests {
    use crate::render::{RenderShape, scene};
    use crate::test_util::doc_with;
    use kurbo::{BezPath, Shape as _};
    use loma_core::geometry::{Point, Shape};
    use loma_core::model::{DoorStyle, FloorFinish, ObjectId, ObjectKind, OpeningKind, WallAnchor};

    fn wall() -> ObjectKind {
        ObjectKind::Wall {
            start: Point::new(0., 0.),
            end: Point::new(4000., 0.),
            thickness: 200.,
            height: 2500.,
        }
    }

    fn door(wall: ObjectId, style: DoorStyle) -> ObjectKind {
        ObjectKind::Opening {
            on: WallAnchor { wall, at: 1000. },
            width: 800.,
            kind: OpeningKind::Door {
                style,
                height: 2100.,
                flip_hinge: false,
                flip_side: false,
            },
        }
    }

    fn paths(items: &[crate::render::RenderItem], class: &str) -> Vec<BezPath> {
        items
            .iter()
            .filter(|i| i.class.split(' ').any(|c| c == class))
            .filter_map(|i| match &i.shape {
                RenderShape::Path { d, .. } => BezPath::from_svg(d).ok(),
                _ => None,
            })
            .collect()
    }

    fn room(name: &str, shape: &Shape, holes: &[Shape]) -> loma_core::model::Object {
        let kind = ObjectKind::Room {
            shape: shape.clone(),
            holes: holes.to_vec(),
            floor: FloorFinish::Wood,
            height: 2500.,
            seed: None,
        };
        let layer = loma_core::model::Document::new("g", 0).layers[0].id;
        loma_core::model::Object::new(name, kind, layer)
    }

    #[test]
    fn a_wall_is_solid_with_a_gap_for_its_door() {
        let mut d = doc_with(vec![wall()]);
        let w = d.objects[0].id;
        d = {
            let mut kinds: Vec<ObjectKind> = d.objects.iter().map(|o| o.kind.clone()).collect();
            kinds.push(door(w, DoorStyle::Single));
            let mut nd = doc_with(kinds);
            // keep the wall's id so the door points at it
            nd.objects[0].id = w;
            nd
        };
        let items = scene(&d, &[]);
        let walls = paths(&items, "house-wall");
        assert_eq!(walls.len(), 1);
        let p = &walls[0];
        assert!(p.contains(kurbo::Point::new(2500., 0.)));
        assert!(p.contains(kurbo::Point::new(300., 50.)));
        assert!(
            !p.contains(kurbo::Point::new(1000., 0.)),
            "the doorway is open"
        );
        // the doorway has a threshold across the wall, under the swing
        let pane = items
            .iter()
            .find(|i| i.class == "opening-pane")
            .expect("a threshold");
        assert!(pane.fill.is_some());
        let pb = paths(&items, "opening-pane")[0].bounding_box();
        assert!(
            (pb.width() - 800.).abs() < 1. && (pb.height() - 200.).abs() < 1.,
            "{pb:?}"
        );
        let doors = paths(&items, "opening");
        assert_eq!(doors.len(), 1);
        // a swing: curves, and the leaf reaches a door's width off the wall
        let b = doors[0].bounding_box();
        assert!(b.height() >= 800., "{b:?}");
        assert!(
            doors[0]
                .elements()
                .iter()
                .any(|e| matches!(e, kurbo::PathEl::CurveTo(..)))
        );
    }

    #[test]
    fn sliding_doors_and_windows_stay_inside_the_wall() {
        for kind in [
            OpeningKind::Door {
                style: DoorStyle::Sliding,
                height: 2100.,
                flip_hinge: false,
                flip_side: false,
            },
            OpeningKind::Window {
                sill: 900.,
                head: 2100.,
            },
        ] {
            let mut d = doc_with(vec![wall()]);
            let w = d.objects[0].id;
            let mut o = d.objects[0].clone();
            o.id = ObjectId::new();
            o.kind = ObjectKind::Opening {
                on: WallAnchor { wall: w, at: 2000. },
                width: 1200.,
                kind,
            };
            d.objects.push(o);
            let items = scene(&d, &[]);
            let b = paths(&items, "opening")[0].bounding_box();
            assert!(
                b.y0 >= -101. && b.y1 <= 101. && b.x0 >= 1399. && b.x1 <= 2601.,
                "{kind:?} {b:?}"
            );
        }
    }

    /// A 4 × 3 m room with a 1 × 0.5 m hole in the middle.
    fn holed() -> ObjectKind {
        ObjectKind::Room {
            shape: Shape::rect(Point::ZERO, 4000., 3000.),
            holes: vec![Shape::rect(Point::new(1500., 1250.), 1000., 500.)],
            floor: FloorFinish::Tile,
            height: 2500.,
            seed: Some(Point::new(500., 500.)),
        }
    }

    #[test]
    fn a_hole_is_left_out_of_the_floor_and_the_name_kept_out_of_it() {
        let items = scene(&doc_with(vec![holed()]), &[]);
        let floor = &paths(&items, "floor-tile")[0];
        // the drawing fills where the outline winds round: not in the hole
        assert_ne!(floor.winding(Point::new(500., 500.)), 0);
        assert_eq!(floor.winding(Point::new(2000., 1500.)), 0);
        let mut texts = Vec::new();
        for i in &items {
            if let RenderShape::Text { text, at, .. } = &i.shape {
                texts.push(text.clone());
                assert!(!(1500. ..2500.).contains(&at.x) || !(1250. ..1750.).contains(&at.y));
            }
        }
        assert_eq!(texts[1], "11.5 m²");
    }

    #[test]
    fn holes_are_empty_whichever_way_the_outlines_wind() {
        use super::with_holes;
        use kurbo::Shape as _;
        let ring = |x: f64, y: f64, w: f64, h: f64, back: bool| {
            let mut p = vec![(x, y), (x + w, y), (x + w, y + h), (x, y + h)];
            if back {
                p.reverse();
            }
            let p: Vec<_> = p.into_iter().map(|(x, y)| Point::new(x, y)).collect();
            Shape::polyline(&p, true)
        };
        for (room, hole) in [(false, false), (false, true), (true, false), (true, true)] {
            let path = with_holes(
                &ring(0., 0., 4000., 3000., room),
                &[ring(1000., 1000., 500., 500., hole)],
            );
            assert_eq!(path.winding(Point::new(1250., 1250.)), 0, "{room} {hole}");
            assert_ne!(path.winding(Point::new(3000., 2000.)), 0, "{room} {hole}");
        }
    }

    #[test]
    fn a_rooms_name_keeps_off_a_wall_standing_in_it() {
        use super::room_texts;
        use crate::plan_labels::text_width;
        use loma_core::model::Document;
        // a wall just under the middle of the room
        let mut d = Document::new("g", 0);
        let wall = Shape::rect(Point::new(1000., 1650.), 2000., 100.);
        let shape = Shape::rect(Point::ZERO, 4000., 3000.);
        let holes = [wall.clone()];
        d.units = loma_core::units::UnitSystem::Metric;
        for (at, text, size) in room_texts(&d, &room("Kitchen", &shape, &holes), &[]) {
            let (w, h) = (text_width(&text, size) / 2., size / 2.);
            let b = wall.bounding_box();
            let apart = at.y + h < b.y0 || at.y - h > b.y1 || at.x + w < b.x0 || at.x - w > b.x1;
            assert!(apart, "{text} at {at:?}");
            // and no further off than it has to be
            assert!(at.distance(Point::new(2000., 1500.)) < 700., "{at:?}");
        }
        // in the middle when nothing is in the way
        let [name, _] = room_texts(&d, &room("Kitchen", &shape, &[]), &[]);
        assert_eq!(name.0.x, 2000.);
        // a name too long for its room stays in the room
        let tiny = Shape::rect(Point::ZERO, 500., 500.);
        let [name, _] = room_texts(
            &d,
            &room("A very long name for a cupboard", &tiny, &[]),
            &[],
        );
        assert!(tiny.contains(name.0));
    }

    #[test]
    fn a_room_is_tinted_and_labelled_with_its_area() {
        let mut d = doc_with(vec![ObjectKind::Room {
            shape: Shape::rect(Point::ZERO, 4000., 3000.),
            holes: vec![],
            floor: FloorFinish::Tile,
            height: 2500.,
            seed: None,
        }]);
        d.objects[0].name = "Kitchen".into();
        let items = scene(&d, &[]);
        assert_eq!(paths(&items, "floor-tile").len(), 1);
        let texts: Vec<String> = items
            .iter()
            .filter_map(|i| match &i.shape {
                RenderShape::Text { text, size, at } => {
                    assert!(*size > 0.0);
                    assert!(at.x > 0. && at.x < 4000. && at.y > 0. && at.y < 3000.);
                    Some(text.clone())
                }
                _ => None,
            })
            .collect();
        assert_eq!(texts, vec!["Kitchen".to_string(), "12.0 m²".to_string()]);
    }

    #[test]
    fn furniture_has_an_outline_and_its_symbol() {
        let mut k = crate::catalog::furniture_def("bed-double")
            .unwrap()
            .kind_at(Point::new(1000., 1000.));
        if let ObjectKind::Furniture { rotation, .. } = &mut k {
            *rotation = 90.;
        }
        let items = scene(&doc_with(vec![k]), &[]);
        let outline = paths(&items, "furniture");
        let marks = paths(&items, "furniture-marks");
        assert_eq!((outline.len(), marks.len()), (1, 1));
        let b = outline[0].bounding_box();
        assert!(
            (b.width() - 2000.).abs() < 1. && (b.height() - 1400.).abs() < 1.,
            "{b:?}"
        );
    }

    fn piece(a: (f64, f64), b: (f64, f64), thickness: f64) -> ObjectKind {
        ObjectKind::Wall {
            start: Point::new(a.0, a.1),
            end: Point::new(b.0, b.1),
            thickness,
            height: 2500.,
        }
    }

    #[test]
    fn walls_are_drawn_with_their_joins_and_no_seam() {
        // a 45° corner, and an interior wall ending in the first one's body
        let d = doc_with(vec![
            piece((0., 0.), (4000., 0.), 300.),
            piece((4000., 0.), (6000., 2000.), 300.),
            piece((2000., 0.), (2000., 3000.), 100.),
        ]);
        let walls = paths(&scene(&d, &[]), "house-wall");
        assert_eq!(walls.len(), 3);
        // the joint edge is the very same two points in both outlines
        let corners = |p: &BezPath| -> Vec<(i64, i64)> {
            p.elements()
                .iter()
                .filter_map(|e| e.end_point())
                .map(|q| ((q.x * 100.).round() as i64, (q.y * 100.).round() as i64))
                .collect()
        };
        let (a, b) = (corners(&walls[0]), corners(&walls[1]));
        let mut shared: Vec<_> = a.iter().filter(|q| b.contains(q)).collect();
        shared.sort();
        shared.dedup();
        assert_eq!(shared.len(), 2, "{a:?} {b:?}");
        // the interior wall starts at the outer wall's face
        assert!((walls[2].bounding_box().y0 - 150.).abs() < 0.01);
    }

    #[test]
    fn a_door_reaching_into_a_corner_still_leaves_a_clean_gap() {
        let mut d = doc_with(vec![
            piece((0., 0.), (4000., 0.), 300.),
            piece((4000., 0.), (4000., 3000.), 300.),
        ]);
        let wall = d.objects[0].id;
        let mut o = d.objects[0].clone();
        o.id = ObjectId::new();
        o.kind = door(wall, DoorStyle::Single);
        if let ObjectKind::Opening { on, .. } = &mut o.kind {
            on.at = 3600.; // up to the very end, as an old design may have it
        }
        d.objects.push(o);
        let walls = paths(&scene(&d, &[]), "house-wall");
        assert!(walls[0].contains(kurbo::Point::new(3100., 0.)));
        assert!(!walls[0].contains(kurbo::Point::new(3700., 0.)));
        assert!(walls[1].contains(kurbo::Point::new(4000., 1000.)));
    }
}
