//! Windows and doors in the holes of a house wall.

use loma_core::model::{Document, DoorStyle, Object, ObjectKind, OpeningKind};

use crate::MeshData;
use crate::furniture::{OAK, PAINT, STEEL, about};
use crate::house::{FLOOR_M, Hole, holes};
use crate::parts::{Parts, Stuff};
use Stuff::{Metal, Painted, Timber};

/// How wide the frame of a window is, and half its depth (metres).
const FRAME: f64 = 0.055;
const FRAME_DEEP: f64 = 0.035;
/// The boards inside a doorway, and the trim round it on both faces.
const LINING: f64 = 0.025;
const TRIM: f64 = 0.018;
const TRIM_WIDE: f64 = 0.05;
/// A hole smaller than this has no frame or door.
const SMALL: f64 = 0.15;

/// A hole along its wall: metres, with the face of the wall `t` from its middle.
struct Place {
    x: [f64; 2],
    y: [f64; 2],
    t: f64,
    /// How far trim may reach: to the next hole, the wall's end or its top.
    room: [f64; 2],
    top: f64,
}

/// The windows and doors of a wall, in the holes cut for them.
pub(crate) fn openings(doc: &Document, wall: &Object) -> Vec<MeshData> {
    let ObjectKind::Wall {
        start,
        end,
        thickness,
        height,
    } = &wall.kind
    else {
        return vec![];
    };
    let way = *end - *start;
    let len = way.hypot();
    let at = [start.x / 1000.0, 0.0, start.y / 1000.0];
    let mut p = Parts::new(at, way.atan2());
    let top = doc.reach(wall.storey, height.max(1.0)).1;
    let holes = holes(doc, wall);
    for (i, h) in holes.iter().enumerate() {
        if !doc.layer(h.opening.layer).is_some_and(|l| l.visible) {
            continue;
        }
        // neighbours share what wall there is between them
        let before = i.checked_sub(1).map_or(-len, |k| holes[k].to);
        let after = holes.get(i + 1).map_or(2.0 * len, |n| n.from);
        let room = [
            ((before + h.from) / 2.0).max(0.0),
            ((h.to + after) / 2.0).min(len),
        ];
        let place = Place {
            x: [h.from / 1000.0, h.to / 1000.0],
            y: [h.low, h.high],
            t: thickness / 2000.0,
            room: room.map(|v| v / 1000.0),
            top: top / 1000.0,
        };
        fill(&mut p, h, &place);
    }
    p.finish()
}

fn fill(p: &mut Parts, h: &Hole, at: &Place) {
    let ObjectKind::Opening { kind, .. } = &h.opening.kind else {
        return;
    };
    let small = at.x[1] - at.x[0] < SMALL || at.y[1] - at.y[0] < SMALL;
    match kind {
        OpeningKind::Window { .. } if small => p.pane(at.x, at.y, 0.0),
        OpeningKind::Window { .. } => window(p, at),
        OpeningKind::Door { .. } if small => {}
        OpeningKind::Door {
            style,
            flip_hinge,
            flip_side,
            ..
        } => {
            doorway(p, at);
            let side = if *flip_side { -1.0 } else { 1.0 };
            let wide = at.x[1] - at.x[0];
            match style {
                DoorStyle::Single if *flip_hinge => leaf(p, at, at.x[1], -1.0, side, wide),
                DoorStyle::Single => leaf(p, at, at.x[0], 1.0, side, wide),
                DoorStyle::Double => {
                    leaf(p, at, at.x[0], 1.0, side, wide / 2.0);
                    leaf(p, at, at.x[1], -1.0, side, wide / 2.0);
                }
                DoorStyle::Sliding => sliding(p, at),
            }
        }
    }
}

/// Glass in a white frame with uprights about `each` metres apart, its middle
/// at `z` and `deep` to both sides of it.
fn glazed(p: &mut Parts, x: [f64; 2], y: [f64; 2], z: f64, deep: f64, each: f64) {
    let wide = x[1] - x[0];
    let f = FRAME.min(0.25 * wide).min(0.25 * (y[1] - y[0]));
    let zs = [z - deep, z + deep];
    for rail in [[y[0], y[0] + f], [y[1] - f, y[1]]] {
        p.block(Painted, PAINT, x, rail, zs, 0.006);
    }
    let n = about(wide, each, 60);
    for i in 0..=n {
        let a = x[0] + (wide - f) * i as f64 / n as f64;
        let between = [y[0] + 0.9 * f, y[1] - 0.9 * f];
        p.block(Painted, PAINT, [a, a + f], between, zs, 0.006);
    }
    let inside = |r: [f64; 2]| [r[0] + 0.5 * f, r[1] - 0.5 * f];
    p.pane(inside(x), inside(y), z);
}

fn window(p: &mut Parts, at: &Place) {
    let sill = 0.03;
    let out = at.t + 0.05;
    let under = [at.y[0], at.y[0] + sill];
    p.block(Painted, PAINT, at.x, under, [-out, out], 0.008);
    let deep = FRAME_DEEP.min(0.9 * at.t);
    glazed(p, at.x, [at.y[0] + sill, at.y[1]], 0.0, deep, 0.8);
}

/// The lining of a doorway and the trim round it.
fn doorway(p: &mut Parts, at: &Place) {
    let ([a, b], [low, high]) = (at.x, at.y);
    let across = [-at.t, at.t];
    p.block(Painted, PAINT, [a, a + LINING], [low, high], across, 0.0);
    p.block(Painted, PAINT, [b - LINING, b], [low, high], across, 0.0);
    let over = [high - LINING, high];
    p.block(Painted, PAINT, [a, b], over, across, 0.0);
    let left = (a - TRIM_WIDE).max(at.room[0]);
    let right = (b + TRIM_WIDE).min(at.room[1]);
    let up = (high + TRIM_WIDE).min(at.top);
    for s in [-1.0, 1.0] {
        let z = [s * at.t, s * (at.t + TRIM)];
        p.block(Painted, PAINT, [left, a], [low, up], z, 0.004);
        p.block(Painted, PAINT, [b, right], [low, up], z, 0.004);
        p.block(Painted, PAINT, [a, b], [high, up], z, 0.004);
    }
}

/// A door of `wide` metres standing open, as the plan draws it: hung at `x`,
/// straight out on `side` of the wall. Its thickness goes `inward`.
fn leaf(p: &mut Parts, at: &Place, x: f64, inward: f64, side: f64, wide: f64) {
    let from = at.t + TRIM;
    let to = from + wide - 2.0 * LINING;
    let low = at.y[0] + FLOOR_M + 0.006;
    let high = at.y[1] - LINING - 0.004;
    if to - from < 0.05 || high - low < 0.1 {
        return;
    }
    let (w, h) = (to - from, high - low);
    let thick = 0.04;
    let z = |a: f64, b: f64| [side * a, side * b];
    let across = |a: f64, b: f64| [x + inward * a, x + inward * b];
    p.block(
        Timber,
        OAK,
        across(0.0, thick),
        [low, high],
        z(from, to),
        0.004,
    );
    let edge = (0.16 * w).min(0.13);
    let (bar, hold) = ((0.02 * h).min(0.02), low + (0.48 * h).min(1.0));
    for (a, b) in [(-0.006, 0.0), (thick, thick + 0.006)] {
        // two panels, and a handle between them
        for y in [
            [low + 0.08 * h, hold - 0.04 * h],
            [hold + 0.06 * h, high - 0.07 * h],
        ] {
            let panel = z(from + edge, to - edge);
            p.block(Timber, OAK, across(a, b), y, panel, 0.003);
        }
        let out = if a < 0.0 {
            (-0.05, 0.0)
        } else {
            (thick, thick + 0.05)
        };
        let grip = z(to - 0.9 * edge, to - 0.9 * edge + bar);
        p.block(
            Metal,
            STEEL,
            across(out.0, out.1),
            [hold, hold + bar],
            grip,
            0.0,
        );
        let bar_x = if a < 0.0 {
            (-0.05, -0.035)
        } else {
            (thick + 0.035, thick + 0.05)
        };
        let long = z(to - 0.9 * edge - 0.6 * edge, to - 0.9 * edge + bar);
        p.block(
            Metal,
            STEEL,
            across(bar_x.0, bar_x.1),
            [hold, hold + bar],
            long,
            0.004,
        );
    }
}

/// Two glass doors that slide past each other, as on the plan.
fn sliding(p: &mut Parts, at: &Place) {
    let wide = 0.55 * (at.x[1] - at.x[0]);
    let y = [at.y[0] + FLOOR_M, at.y[1] - LINING];
    let (z, deep) = (at.t / 3.0, (0.3 * at.t).min(0.02));
    if y[1] - y[0] < 0.1 {
        return;
    }
    glazed(p, [at.x[0] + LINING, at.x[0] + wide], y, z, deep, 50.0);
    glazed(p, [at.x[1] - wide, at.x[1] - LINING], y, -z, deep, 50.0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{SurfaceKind, build};
    use loma_core::command::Command;
    use loma_core::geometry::Point;
    use loma_core::model::{ObjectId, WallAnchor};
    use loma_editor::render::RenderShape;

    fn add(d: &mut Document, kind: ObjectKind) -> ObjectId {
        let object = Object::new("x", kind, d.layers[0].id);
        let (id, index) = (object.id, d.objects.len());
        d.apply(Command::Insert { object, index }, 0).unwrap();
        id
    }

    fn wall(a: (f64, f64), b: (f64, f64)) -> ObjectKind {
        ObjectKind::Wall {
            start: Point::from(a),
            end: Point::from(b),
            thickness: 200.,
            height: 2500.,
        }
    }

    fn window(wall: ObjectId, at: f64, width: f64, sill: f64, head: f64) -> ObjectKind {
        ObjectKind::Opening {
            on: WallAnchor { wall, at },
            width,
            kind: OpeningKind::Window { sill, head },
        }
    }

    fn door(wall: ObjectId, style: DoorStyle, width: f64, flips: (bool, bool)) -> ObjectKind {
        ObjectKind::Opening {
            on: WallAnchor { wall, at: 2000. },
            width,
            kind: OpeningKind::Door {
                style,
                height: 2100.,
                flip_hinge: flips.0,
                flip_side: flips.1,
            },
        }
    }

    fn of(made: &[MeshData], kind: SurfaceKind) -> Vec<[f64; 3]> {
        let some = made.iter().filter(|m| m.kind == kind);
        some.flat_map(|m| &m.positions)
            .map(|p| p.map(f64::from))
            .collect()
    }

    #[test]
    fn glass_fits_its_hole() {
        // (where, width, sill, head), and how wide and high its glass may be
        let cases: [&[(f64, f64, f64, f64)]; 5] = [
            &[(2000., 1200., 900., 2100.)],
            &[(700., 1200., 900., 2100.)], // by the corner
            &[(2000., 1200., 900., 2100.), (2900., 1200., 300., 1500.)],
            &[(2000., 1200., 1200., 3000.)],
            &[(2000., 140., 900., 2100.), (3000., 900., 0., 100.)],
        ];
        for case in cases {
            let mut d = Document::new("g", 0);
            let w = add(&mut d, wall((0., 0.), (5000., 0.)));
            add(&mut d, wall((0., 0.), (0., 4000.))); // a corner at its start
            for c in case {
                add(&mut d, window(w, c.0, c.1, c.2, c.3));
            }
            let made = openings(&d, &d.objects[0]);
            let holes = holes(&d, &d.objects[0]);
            assert_eq!(holes.len(), case.len());
            let eps = 1e-5;
            let inside = |p: &[f64; 3]| {
                holes.iter().any(|h| {
                    let x = h.from / 1000. - eps..h.to / 1000. + eps;
                    x.contains(&p[0]) && (h.low - eps..h.high + eps).contains(&p[1])
                })
            };
            for m in &made {
                for t in m.indices.chunks(3) {
                    let c = [t[0], t[1], t[2]].map(|i| m.positions[i as usize].map(f64::from));
                    for k in 0..100 {
                        // all over the triangle
                        let (a, b) = (f64::from(k % 10) / 9., f64::from(k / 10) / 9.);
                        let (a, b) = if a + b > 1. { (1. - a, 1. - b) } else { (a, b) };
                        let p = [0, 1, 2]
                            .map(|i| c[0][i] + (c[1][i] - c[0][i]) * a + (c[2][i] - c[0][i]) * b);
                        assert!(inside(&p), "{case:?} {:?} {p:?}", m.kind);
                        assert!(p[2].abs() < 0.1501);
                    }
                }
            }
            // every hole has its glass, nearly as big as the hole
            let glass = made.iter().find(|m| m.kind == SurfaceKind::Glass).unwrap();
            assert_eq!(glass.indices.len(), 6 * case.len());
            for (q, h) in glass.positions.chunks(4).zip(&holes) {
                let wide = f64::from(q[1][0] - q[0][0]);
                assert!((h.to - h.from) / 1000. - wide < 0.06, "{wide}");
                assert!(h.high - h.low - f64::from(q[2][1] - q[1][1]) < 0.09);
            }
        }
    }

    /// Where the plan draws the tip of an open door (mm).
    fn tips(d: &Document) -> Vec<Point> {
        let items = loma_editor::render::scene(d, &[]);
        let it = (items.iter())
            .filter(|i| i.class == "opening")
            .find_map(|i| match &i.shape {
                RenderShape::Path { d, closed: false } => Some(d.clone()),
                _ => None,
            });
        // "M hinge L tip M tip C swing", once for each leaf
        let path = kurbo::BezPath::from_svg(&it.expect("a door")).unwrap();
        (path.elements().iter())
            .filter_map(|e| match e {
                kurbo::PathEl::LineTo(p) => Some(*p),
                _ => None,
            })
            .collect()
    }

    fn turned(deg: f64) -> (f64, f64) {
        let (s, c) = deg.to_radians().sin_cos();
        (1000. + 5000. * c, 2000. + 5000. * s)
    }

    #[test]
    fn a_door_opens_as_on_the_plan() {
        for deg in [0., 90., 200.] {
            for flips in [(false, false), (true, false), (false, true), (true, true)] {
                for (style, n) in [(DoorStyle::Single, 1), (DoorStyle::Double, 2)] {
                    let mut d = Document::new("g", 0);
                    let w = add(&mut d, wall((1000., 2000.), turned(deg)));
                    add(&mut d, door(w, style, 900. * f64::from(n), flips));
                    let leaves = of(&openings(&d, &d.objects[0]), SurfaceKind::Timber);
                    let tips = tips(&d);
                    assert_eq!(tips.len(), n as usize);
                    let off =
                        |p: &[f64; 3], t: &Point| (p[0] - t.x / 1000.).hypot(p[2] - t.y / 1000.);
                    for tip in &tips {
                        let near = leaves.iter().map(|p| off(p, tip)).fold(9., f64::min);
                        assert!(near < 0.06, "{deg} {flips:?} {style:?} {near}");
                    }
                    // and no leaf stands anywhere else
                    for p in &leaves {
                        let near = tips.iter().map(|t| off(p, t)).fold(9., f64::min);
                        assert!(near < 0.95, "{deg} {flips:?} {style:?} {p:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn sliding_doors_stay_in_the_wall() {
        let mut d = Document::new("g", 0);
        let w = add(&mut d, wall((0., 0.), (5000., 0.)));
        add(&mut d, door(w, DoorStyle::Sliding, 1800., (false, false)));
        let made = openings(&d, &d.objects[0]);
        let glass = of(&made, SurfaceKind::Glass);
        assert_eq!(glass.len(), 8);
        let middle = |q: &[[f64; 3]]| q.iter().map(|p| p[0]).sum::<f64>() / 4.;
        // as drawn: the first on the left of the way the wall runs
        assert!((glass[0][2] - 0.1 / 3.).abs() < 1e-6 && middle(&glass[..4]) < 2.);
        assert!((glass[4][2] + 0.1 / 3.).abs() < 1e-6 && middle(&glass[4..]) > 2.);
        let all = made.iter().flat_map(|m| &m.positions);
        assert!(
            all.into_iter()
                .all(|p| f64::from(p[2].abs()) < 0.1 + TRIM + 1e-5)
        );
        assert!(of(&made, SurfaceKind::Timber).is_empty());
    }

    #[test]
    fn a_hidden_window_is_only_a_hole() {
        let mut d = Document::new("g", 0);
        let w = add(&mut d, wall((0., 0.), (5000., 0.)));
        add(&mut d, window(w, 2000., 1200., 900., 2100.));
        let whole = build(&d).meshes;
        let hidden = loma_core::model::Layer {
            visible: false,
            id: loma_core::model::LayerId::new(),
            ..d.layers[0].clone()
        };
        d.objects[1].layer = hidden.id;
        d.layers.push(hidden);
        let made = build(&d).meshes;
        let of = |m: &[MeshData], k| m.iter().find(|m| m.kind == k).cloned();
        assert!(of(&whole, SurfaceKind::Glass).is_some());
        assert!(of(&made, SurfaceKind::Glass).is_none());
        assert!(of(&made, SurfaceKind::Painted).is_none());
        let wall = |m| of(m, SurfaceKind::HouseWall).unwrap();
        assert_eq!(wall(&whole), wall(&made));
    }

    #[test]
    fn any_opening_gives_sound_parts() {
        for t in [10., 100., 1000.] {
            for (width, high) in [(50., 50.), (200., 200.), (800., 2100.), (9000., 2500.)] {
                for style in [DoorStyle::Single, DoorStyle::Double, DoorStyle::Sliding] {
                    let mut d = Document::new("g", 0);
                    let mut w = wall((0., 0.), (10_000., 0.));
                    if let ObjectKind::Wall { thickness, .. } = &mut w {
                        *thickness = t;
                    }
                    let w = add(&mut d, w);
                    let mut o = door(w, style, width, (false, false));
                    if let ObjectKind::Opening {
                        on,
                        kind: OpeningKind::Door { height, .. },
                        ..
                    } = &mut o
                    {
                        *height = high;
                        on.at = 5000.;
                    }
                    add(&mut d, o);
                    for p in openings(&d, &d.objects[0])
                        .iter()
                        .flat_map(|m| &m.positions)
                    {
                        assert!(p.iter().all(|v| v.is_finite()));
                        assert!(p[1] > -1e-5 && p[1] < 2.5001);
                    }
                }
            }
        }
    }

    #[test]
    fn a_door_is_oak() {
        let mut d = Document::new("g", 0);
        let w = add(&mut d, wall((0., 0.), (5000., 0.)));
        add(&mut d, door(w, DoorStyle::Single, 900., (false, false)));
        let made = openings(&d, &d.objects[0]);
        let m = made.iter().find(|m| m.kind == SurfaceKind::Timber).unwrap();
        let oak = [0, 1, 2].map(|i| crate::textures::to_linear(OAK[i]));
        assert!(m.paint.iter().all(|p| *p == oak));
    }

    #[test]
    fn nothing_flickers() {
        for style in [DoorStyle::Single, DoorStyle::Double, DoorStyle::Sliding] {
            let mut d = Document::new("g", 0);
            let w = add(&mut d, wall((0., 0.), (6000., 0.)));
            add(&mut d, door(w, style, 1600., (false, false)));
            add(&mut d, window(w, 4000., 1800., 900., 2100.));
            let found = crate::parts::flicker(&openings(&d, &d.objects[0]));
            assert_eq!(found, None, "{style:?}");
        }
    }
}
