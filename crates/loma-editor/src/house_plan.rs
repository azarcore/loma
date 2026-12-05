//! The house on the plan: solid walls with gaps for doors and windows, door
//! swings and window marks, tinted rooms with name and area, furniture symbols.

use kurbo::{Affine, BezPath, Ellipse, Line, Shape as _, Vec2};
use loma_core::geometry::Point;
use loma_core::model::{Color, Document, FloorFinish, Object, ObjectKind, OpeningKind};
use loma_core::query::{clamp_at, opening_span};
use loma_core::units::format_area;

use crate::catalog::{FurnitureSymbol, furniture_def};
use crate::house::{floor_color, room_area, segments};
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

/// A rectangle along `a`→`b`, `half` either side, from `from` to `to` along it.
fn slab(p: &mut BezPath, a: Point, dir: Vec2, half: f64, from: f64, to: f64) {
    let n = Vec2::new(-dir.y, dir.x) * half;
    let (s, e) = (a + dir * from, a + dir * to);
    p.move_to(s + n);
    p.line_to(e + n);
    p.line_to(e - n);
    p.line_to(s - n);
    p.close_path();
}

/// Spans along segment `seg` of `wall` taken by its doors and windows.
fn gaps(doc: &Document, wall: &Object, seg: usize, len: f64) -> Vec<(f64, f64)> {
    let mut g: Vec<(f64, f64)> = doc
        .objects
        .iter()
        .filter_map(|o| match &o.kind {
            ObjectKind::Opening {
                wall: w,
                segment,
                at,
                width,
                ..
            } if *w == wall.id && *segment == seg => {
                clamp_at(len, *at, *width).map(|c| (c - width / 2.0, c + width / 2.0))
            }
            _ => None,
        })
        .collect();
    g.sort_by(|x, y| x.0.total_cmp(&y.0));
    g
}

/// Centre of mass of a polygon (None if it has no area).
fn centroid(pts: &[Point]) -> Option<Point> {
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

/// The plan items for a house object (openings are drawn by `opening_items`).
pub(crate) fn items(doc: &Document, o: &Object, selected: bool) -> Vec<RenderItem> {
    match &o.kind {
        ObjectKind::Wall {
            shape, thickness, ..
        } => {
            let half = thickness.max(1.0) / 2.0;
            let mut p = BezPath::new();
            for (i, (a, b)) in segments(shape).into_iter().enumerate() {
                let len = a.distance(b);
                if len < 1e-6 {
                    continue;
                }
                let dir = (b - a) / len;
                // square ends so corners close; the gaps of doors and windows left open
                let mut start = -half;
                for (g0, g1) in gaps(doc, o, i, len) {
                    if g0 > start {
                        slab(&mut p, a, dir, half, start, g0);
                    }
                    start = start.max(g1);
                }
                if len + half > start {
                    slab(&mut p, a, dir, half, start, len + half);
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
        ObjectKind::Room { shape, floor, .. } => {
            let fill = o.style.fill.or(Some(floor_color(*floor)));
            let mut out = vec![item(
                o,
                RenderShape::Path {
                    d: shape.to_bez_path().to_svg(),
                    closed: true,
                },
                fill,
                None,
                selected,
                floor_class(*floor),
            )];
            let b = shape.bounding_box();
            let size = (b.width().min(b.height()) * 0.07).clamp(120.0, 320.0);
            let c = centroid(&shape.flatten(10.0)).unwrap_or(b.center());
            let at = if shape.contains(c) { c } else { b.center() };
            let area = format_area(room_area(shape), doc.units);
            out.push(item(
                o,
                RenderShape::Text {
                    at: Point::new(at.x, at.y - size * 0.6),
                    text: o.name.clone(),
                    size,
                },
                None,
                None,
                false,
                "room-name",
            ));
            out.push(item(
                o,
                RenderShape::Text {
                    at: Point::new(at.x, at.y + size * 0.7),
                    text: area,
                    size: size * 0.8,
                },
                None,
                None,
                false,
                "room-area",
            ));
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
    use loma_core::model::{DoorStyle, FloorFinish, ObjectId, ObjectKind, OpeningKind};

    fn wall() -> ObjectKind {
        ObjectKind::Wall {
            shape: Shape::polyline(&[Point::new(0., 0.), Point::new(4000., 0.)], false),
            thickness: 200.,
            height: 2500.,
        }
    }

    fn door(wall: ObjectId, style: DoorStyle) -> ObjectKind {
        ObjectKind::Opening {
            wall,
            segment: 0,
            at: 1000.,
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
                wall: w,
                segment: 0,
                at: 2000.,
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

    #[test]
    fn a_room_is_tinted_and_labelled_with_its_area() {
        let mut d = doc_with(vec![ObjectKind::Room {
            shape: Shape::rect(Point::ZERO, 4000., 3000.),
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
}
