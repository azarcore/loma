//! The Roof tool: a click covers a house, a drag draws one piece; and the
//! handles on a piece.

use kurbo::Vec2;
use loma_core::command::Command;
use loma_core::geometry::{
    LEAN_TO_PITCH, LaidRoof, NoRoof, Point, ROOF_OVERHANG, ROOF_PITCH, ROOF_SIDE_MAX,
    ROOF_SIDE_MIN, roof_corners,
};
use loma_core::model::{Covering, Object, ObjectKind, RoofStyle, StoreyId, normalize_degrees};
use loma_core::query::{SnapSettings, houses, lay_roofs, snap};
use loma_core::units::format_length;

use crate::handles::{Handle, HandleKind};
use crate::render::{RenderShape, outline};
use crate::state::{EditorState, Gesture};
use crate::strings::EN;
use crate::tools::{Input, Key, Modifiers, Preview, ToolKind};

/// The layer roofs go on, so they can be hidden or locked at once.
const ROOF_LAYER: &str = "Roof";
/// A piece drawn this close (mm) to a wall runs along it.
const ALONG_WALL: f64 = 1000.0;
/// Rotation step with Shift held (degrees).
const TURN_STEP: f64 = 15.0;

fn piece(laid: &LaidRoof) -> ObjectKind {
    ObjectKind::Roof {
        center: laid.center,
        length: laid.length,
        width: laid.width,
        rotation: laid.rotation,
        style: if laid.lean_to {
            RoofStyle::Slope
        } else {
            RoofStyle::Gable
        },
        pitch: if laid.lean_to {
            LEAN_TO_PITCH
        } else {
            ROOF_PITCH
        },
        overhang: ROOF_OVERHANG,
        covering: Covering::Tiles,
    }
}

/// A piece as it is about to be: its edge, and its ridge if it has one.
fn shown(kind: &ObjectKind) -> Vec<RenderShape> {
    let mut out = vec![outline(kind)];
    if let ObjectKind::Roof {
        center,
        length,
        rotation,
        style: RoofStyle::Gable,
        ..
    } = kind
    {
        let along = Vec2::from_angle(rotation.to_radians()) * (length / 2.0);
        out.push(RenderShape::Line {
            from: *center - along,
            to: *center + along,
        });
    }
    out
}

/// Put `pieces` on a layer of their own, in one undo step, and show the
/// highest floor that got one with its pieces selected.
fn insert(s: &mut EditorState, pieces: Vec<(Option<StoreyId>, ObjectKind)>, now_ms: i64) {
    let (layer, make) = crate::house_tools::layer_called(s, ROOF_LAYER);
    let objects: Vec<Object> = (pieces.into_iter())
        .map(|(storey, kind)| Object {
            storey,
            ..Object::new(EN.kind_roof, kind, layer)
        })
        .collect();
    let highest =
        |f: &Option<StoreyId>| f.and_then(|id| s.doc().storeys.iter().position(|s| s.id == id));
    let Some(top) = objects.iter().map(|o| o.storey).max_by_key(highest) else {
        return;
    };
    let on_top: Vec<_> = (objects.iter())
        .filter(|o| o.storey == top)
        .map(|o| o.id)
        .collect();
    let several = on_top.len() < objects.len();
    let count = s.doc().objects.len();
    let inserts = objects.into_iter().enumerate();
    let inserts = inserts.map(|(i, object)| Command::Insert {
        object,
        index: count + i,
    });
    let commands = make.into_iter().chain(inserts).collect();
    // what is on no floor of its own goes on the floor on screen
    let shown = s.floor;
    s.floor = None;
    let done = s.execute(Command::Batch { commands }, now_ms);
    s.floor = shown;
    if !done {
        return;
    }
    let moved = s.floor() != top;
    if moved {
        s.show_floor(top);
    }
    s.set_tool(ToolKind::Select);
    s.selection = on_top;
    if several {
        s.notice = Some(EN.roof_on_floors);
    } else if moved {
        s.notice = Some(EN.roof_on_top);
    }
}

/// The corner at `p`: on a house's outer corner or face, else on the grid.
fn corner(s: &EditorState, p: Point, m: Modifiers) -> Point {
    if m.alt {
        return p;
    }
    if s.snap_objects {
        let near = s.viewport.px_to_mm(s.snap_radius_px);
        let rings = houses(s.doc(), s.floor());
        let nearest = |points: Vec<Point>| {
            (points.into_iter())
                .filter(|q| q.distance(p) <= near)
                .min_by(|a, b| a.distance(p).total_cmp(&b.distance(p)))
        };
        let corners = rings.iter().flatten().copied().collect();
        let edges = || {
            let sides = rings
                .iter()
                .flat_map(|r| (0..r.len()).map(move |i| (r[i], r[(i + 1) % r.len()])));
            let foot = |(a, b): (Point, Point)| {
                let v = b - a;
                a + v * ((p - a).dot(v) / v.hypot2().max(1e-9)).clamp(0.0, 1.0)
            };
            nearest(sides.map(foot).collect())
        };
        if let Some(q) = nearest(corners).or_else(edges) {
            return q;
        }
    }
    let settings = SnapSettings {
        grid: s.snap_grid.then_some(s.grid),
        objects: false,
        radius: 0.0,
    };
    snap(s.doc(), p, &settings, &[]).point
}

/// Along the house wall beside `p`; else straight on the plan. Between -45°
/// and 45°.
fn direction(s: &EditorState, p: Point) -> f64 {
    let wall = (s.view().objects.iter())
        .filter_map(|o| match o.kind {
            ObjectKind::Wall { start, end, .. } if start.distance(end) > 1.0 => {
                let v = end - start;
                let t = ((p - start).dot(v) / v.hypot2()).clamp(0.0, 1.0);
                Some(((start + v * t).distance(p), v))
            }
            _ => None,
        })
        .filter(|(d, _)| *d <= ALONG_WALL)
        .min_by(|a, b| a.0.total_cmp(&b.0));
    wall.map_or(0.0, |(_, v)| {
        let turn = v.atan2().to_degrees().rem_euclid(90.0);
        if turn > 45.0 { turn - 90.0 } else { turn }
    })
}

/// The piece from corner to corner, its ridge along the longer side.
fn drawn(s: &EditorState, from: Point, to: Point) -> ObjectKind {
    let turn = direction(s, from);
    let u = Vec2::from_angle(turn.to_radians());
    let v = Vec2::new(-u.y, u.x);
    let d = to - from;
    let (a, b) = (d.dot(u), d.dot(v));
    let size = |x: f64| x.abs().clamp(ROOF_SIDE_MIN, ROOF_SIDE_MAX);
    let center = from + (u * size(a).copysign(a) + v * size(b).copysign(b)) / 2.0;
    let wide = size(a) >= size(b);
    piece(&LaidRoof {
        center,
        length: size(a).max(size(b)),
        width: size(a).min(size(b)),
        rotation: normalize_degrees(if wide { turn } else { turn + 90.0 }),
        lean_to: false,
    })
}

pub(crate) fn roof_tool(s: &mut EditorState, input: Input, now_ms: i64) {
    let pressed = match s.gesture {
        Gesture::Roof { start, press } => Some((start, press)),
        _ => None,
    };
    let dragged =
        |s: &EditorState, press: Point, p: Point| press.distance(p) > s.drag_threshold_mm();
    match input {
        Input::Down(p, m) => {
            let start = corner(s, p, m);
            s.gesture = Gesture::Roof { start, press: p };
        }
        Input::Move(p, m) => {
            if let Some((start, press)) = pressed
                && dragged(s, press, p)
            {
                let kind = drawn(s, start, corner(s, p, m));
                let ObjectKind::Roof {
                    center,
                    length,
                    width,
                    ..
                } = kind
                else {
                    return;
                };
                let units = s.doc().units;
                let size = [length, width]
                    .map(|mm| format_length(mm, units))
                    .join(" × ");
                s.preview = Preview {
                    shapes: shown(&kind),
                    dims: vec![(center, size)],
                    ..Preview::default()
                };
                return;
            }
            let laid = lay_roofs(s.doc(), s.floor(), p).unwrap_or_default();
            s.preview = Preview {
                shapes: laid.iter().flat_map(|(_, l)| shown(&piece(l))).collect(),
                ..Preview::default()
            };
        }
        Input::Up(p, m) => {
            let Some((start, press)) = pressed else {
                return;
            };
            s.gesture = Gesture::Idle;
            s.preview = Preview::default();
            if dragged(s, press, p) {
                let kind = drawn(s, start, corner(s, p, m));
                let floor = s.floor();
                return insert(s, vec![(floor, kind)], now_ms);
            }
            match lay_roofs(s.doc(), s.floor(), p) {
                Ok(laid) => {
                    let pieces = laid.iter().map(|(f, l)| (*f, piece(l))).collect();
                    insert(s, pieces, now_ms);
                }
                Err(no) => {
                    s.notice = Some(match no {
                        NoRoof::Outside => EN.roof_outside,
                        NoRoof::Covered => EN.roof_covered,
                        NoRoof::NotSquare => EN.roof_not_square,
                    });
                }
            }
        }
        Input::Key(Key::Escape, _) => s.cancel_gesture(),
        _ => {}
    }
}

/// The middle of each side of a piece, and the way out of it.
fn sides(kind: &ObjectKind) -> Option<[(Point, Vec2); 4]> {
    let c = roof_corners(kind)?;
    let middle = |i: usize| c[i % 4].midpoint(c[(i + 1) % 4]);
    Some([0, 1, 2, 3].map(|i| {
        let out = middle(i) - middle(i + 2);
        (middle(i), out / out.hypot().max(1e-9))
    }))
}

/// A handle on each side, and one to turn the piece.
pub(crate) fn handles(kind: &ObjectKind, rotate_offset: f64) -> Vec<Handle> {
    let (Some(sides), ObjectKind::Roof { overhang, .. }) = (sides(kind), kind) else {
        return Vec::new();
    };
    let (back, out) = sides[0];
    let sides = sides.iter().enumerate();
    sides
        .map(|(i, (at, _))| Handle {
            kind: HandleKind::Side(i),
            at: *at,
        })
        .chain([Handle {
            kind: HandleKind::Rotate,
            at: back + out * (overhang + rotate_offset),
        }])
        .collect()
}

/// A piece with a handle (which was at `at`) dragged to `target`. The side
/// across stays; a side comes to rest in line with a house's outer face.
pub(crate) fn reshaped(
    s: &EditorState,
    o: &Object,
    handle: HandleKind,
    at: Point,
    target: Point,
    m: Modifiers,
) -> Option<ObjectKind> {
    let mut kind = o.kind.clone();
    let sides = sides(&kind)?;
    let ObjectKind::Roof {
        center,
        length,
        width,
        rotation,
        ..
    } = &mut kind
    else {
        return None;
    };
    match handle {
        HandleKind::Side(i) => {
            let (middle, out) = *sides.get(i)?;
            let mut by = (target - middle).dot(out);
            let size = if i % 2 == 0 { width } else { length };
            if !m.alt {
                let near = s.viewport.px_to_mm(s.snap_radius_px);
                let face = (s.snap_objects.then(|| houses(s.doc(), o.storey)))
                    .into_iter()
                    .flatten()
                    .flatten()
                    .map(|q| (q - middle).dot(out))
                    .filter(|off| (off - by).abs() <= near)
                    .min_by(|a, b| (a - by).abs().total_cmp(&(b - by).abs()));
                // to the centimetre where nothing is near
                by = face.unwrap_or_else(|| ((*size + by) / 10.0).round() * 10.0 - *size);
            }
            let new = (*size + by).clamp(ROOF_SIDE_MIN, ROOF_SIDE_MAX);
            *center += out * ((new - *size) / 2.0);
            *size = new;
        }
        HandleKind::Rotate => {
            let turn = ((target - *center).atan2() - (at - *center).atan2()).to_degrees();
            let step = if m.shift { TURN_STEP } else { 1.0 };
            *rotation = normalize_degrees(((*rotation + turn) / step).round() * step);
        }
        _ => return None,
    }
    kind.is_finite().then_some(kind)
}

#[cfg(test)]
mod tests {
    use loma_core::model::{ObjectId, Storey};
    use loma_core::query::shown_roofs;
    use loma_core::units::UnitSystem;

    use super::*;
    use crate::catalog::{HouseTool, furniture, house_tool};
    use crate::inspector::{Field, FieldError, field_value, inspector_fields};
    use crate::part::Part;
    use crate::roofs::{RoofChange, facts};
    use crate::test_util::{NO, SHIFT, click, plant_at, state_with};

    const ALT: Modifiers = Modifiers { alt: true, ..NO };

    fn p(x: f64, y: f64) -> Point {
        Point::new(x, y)
    }

    /// Outer walls along these middle lines, 300 thick.
    fn walls(s: &mut EditorState, ring: &[(f64, f64)]) {
        s.set_tool(house_tool(HouseTool::ExteriorWall));
        for q in ring.iter().chain(&ring[..1]) {
            click(s, p(q.0, q.1), ALT);
        }
        s.handle(Input::Key(Key::Enter, NO), 1);
        s.set_tool(ToolKind::Select);
        s.selection.clear();
    }

    fn house(ring: &[(f64, f64)]) -> EditorState {
        let mut s = state_with(Vec::new());
        s.set_part(Part::House);
        walls(&mut s, ring);
        s
    }

    /// Outer faces from (-150, -150) to (8150, 6150).
    const PLAIN: [(f64, f64); 4] = [(0., 0.), (8000., 0.), (8000., 6000.), (0., 6000.)];
    const L: [(f64, f64); 6] = [
        (0., 0.),
        (8000., 0.),
        (8000., 6000.),
        (3000., 6000.),
        (3000., 9000.),
        (0., 9000.),
    ];

    fn roof(s: &mut EditorState, x: f64, y: f64) -> Vec<ObjectId> {
        s.set_tool(ToolKind::Roof);
        s.handle(Input::Move(p(x, y), NO), 1);
        click(s, p(x, y), NO);
        s.selection.clone()
    }

    fn drag(s: &mut EditorState, from: Point, to: Point, m: Modifiers) {
        s.handle(Input::Down(from, m), 1);
        s.handle(Input::Move(from.midpoint(to), m), 1);
        s.handle(Input::Move(to, m), 1);
        s.handle(Input::Up(to, m), 1);
    }

    /// (centre, length, width, rotation)
    fn at(s: &EditorState, id: ObjectId) -> (Point, f64, f64, f64) {
        match s.doc().object(id).unwrap().kind {
            ObjectKind::Roof {
                center,
                length,
                width,
                rotation,
                ..
            } => (center, length.round(), width.round(), rotation.round()),
            _ => panic!("no roof"),
        }
    }

    fn count(s: &EditorState) -> usize {
        let is = |o: &&Object| matches!(o.kind, ObjectKind::Roof { .. });
        s.doc().objects.iter().filter(is).count()
    }

    #[test]
    fn a_click_lays_the_roof() {
        let mut s = house(&L);
        let before = s.doc().clone();
        let ids = roof(&mut s, 2000., 2000.);
        assert_eq!((ids.len(), count(&s)), (2, 2));
        assert_eq!(s.tool(), &ToolKind::Select);
        let layer = s.doc().layers.iter().find(|l| l.name == "Roof").unwrap().id;
        assert!(
            ids.iter()
                .all(|i| s.doc().object(*i).unwrap().layer == layer)
        );
        assert!(s.undo(1));
        assert_eq!(s.doc().objects, before.objects);
        assert_eq!(s.doc().layers, before.layers);
    }

    #[test]
    fn pointing_shows_it_first() {
        let mut s = house(&L);
        s.set_tool(ToolKind::Roof);
        s.handle(Input::Move(p(2000., 2000.), NO), 1);
        assert_eq!(s.preview().shapes.len(), 4, "two edges, two ridges");
        s.handle(Input::Move(p(20_000., 2000.), NO), 1);
        assert!(s.preview().shapes.is_empty());
        assert_eq!(count(&s), 0);
    }

    #[test]
    fn a_drag_draws_a_piece() {
        let mut s = house(&PLAIN);
        s.set_tool(ToolKind::Roof);
        // near two outer corners, across
        drag(&mut s, p(-180., -130.), p(8170., 6130.), NO);
        let id = s.selection[0];
        let (center, length, width, rotation) = at(&s, id);
        assert!(center.distance(p(4000., 3000.)) < 1., "{center:?}");
        assert_eq!((length, width, rotation), (8300., 6300., 0.));
        assert_eq!(s.tool(), &ToolKind::Select);
        // away from the house: as drawn, the ridge along the longer side
        s.set_tool(ToolKind::Roof);
        drag(&mut s, p(25_000., 9000.), p(22_000., 4000.), ALT);
        let got = at(&s, s.selection[0]);
        assert_eq!(got, (p(23_500., 6500.), 5000., 3000., 90.));
        // never under half a metre
        s.set_tool(ToolKind::Roof);
        drag(&mut s, p(30_000., 0.), p(33_000., 100.), ALT);
        let got = at(&s, s.selection[0]);
        assert_eq!(got, (p(31_500., 250.), 3000., 500., 0.));
    }

    #[test]
    fn a_piece_drawn_by_a_turned_house_runs_along_it() {
        let turn = |x: f64, y: f64| {
            let (sn, c) = 30f64.to_radians().sin_cos();
            (x * c - y * sn, x * sn + y * c)
        };
        let mut s = house(&PLAIN.map(|(x, y)| turn(x, y)));
        s.set_tool(ToolKind::Roof);
        let (a, b) = (turn(-150., -150.), turn(8150., 6150.));
        drag(&mut s, p(a.0, a.1), p(b.0, b.1), NO);
        let (_, length, width, rotation) = at(&s, s.selection[0]);
        assert_eq!((length, width, rotation), (8300., 6300., 30.));
    }

    #[test]
    fn the_refusals_speak() {
        let mut s = house(&PLAIN);
        roof(&mut s, 2000., 2000.);
        roof(&mut s, 2000., 2000.);
        assert_eq!(s.notice(), Some("This house already has a roof."));
        roof(&mut s, 20_000., 2000.);
        assert_eq!(s.notice(), Some(EN.roof_outside));
        let mut s = house(&[(0., 0.), (8000., 1500.), (8000., 6000.), (0., 6000.)]);
        roof(&mut s, 4000., 4000.);
        assert_eq!(
            s.notice(),
            Some("Loma can lay a roof only on right-angled houses. Drag to draw a piece.")
        );
        assert_eq!(count(&s), 0);
    }

    #[test]
    fn a_house_with_an_upper_floor() {
        let mut s = house(&[(0., 0.), (8000., 0.), (8000., 8000.), (0., 8000.)]);
        let up = Storey {
            id: StoreyId::new(),
            name: String::new(),
            ceiling: 2500.,
        };
        let top = Some(up.id);
        let cmd = Command::SetStoreys {
            ground_ceiling: Some(2500.),
            storeys: vec![up],
        };
        assert!(s.execute(cmd, 1));
        s.set_floor(top);
        walls(
            &mut s,
            &[(0., 0.), (8000., 0.), (8000., 5000.), (0., 5000.)],
        );
        // clicked on the ground: the roof is above, its lean-to on the ground
        for from in [None, top] {
            s.set_floor(from);
            let ids = roof(&mut s, 4000., 2000.);
            assert_eq!((s.floor(), ids.len(), count(&s)), (top, 1, 2));
            assert_eq!(s.notice(), Some(EN.roof_on_floors));
            let low = s.doc().objects.iter().find(|o| {
                matches!(
                    o.kind,
                    ObjectKind::Roof {
                        style: RoofStyle::Slope,
                        ..
                    }
                )
            });
            assert_eq!(low.unwrap().storey, None);
            assert!(s.undo(1));
        }
        // the lean-to alone is on the floor below
        s.set_floor(top);
        roof(&mut s, 4000., 2000.);
        let low = (s.doc().objects.iter())
            .find(|o| matches!(o.kind, ObjectKind::Roof { .. }) && o.storey.is_none())
            .unwrap()
            .id;
        assert!(s.execute(Command::Delete { id: low }, 1));
        s.set_floor(None);
        let ids = roof(&mut s, 4000., 7000.);
        assert_eq!((s.floor(), ids.len(), s.notice()), (None, 1, None));
    }

    fn style(s: &EditorState, id: ObjectId) -> (RoofStyle, Covering) {
        match s.doc().object(id).unwrap().kind {
            ObjectKind::Roof {
                style, covering, ..
            } => (style, covering),
            _ => panic!("no roof"),
        }
    }

    #[test]
    fn change_all_picked_at_once() {
        let mut s = house(&L);
        let ids = roof(&mut s, 2000., 2000.);
        assert_eq!(s.shared_roof_value(Field::Pitch).unwrap(), "35°");
        s.edit_roofs(Field::Pitch, "40", 1).unwrap();
        assert_eq!(s.shared_roof_value(Field::Pitch).unwrap(), "40°");
        assert!(s.undo(1));
        assert_eq!(s.shared_roof_value(Field::Pitch).unwrap(), "35°");
        s.set_roofs(&ids[..1], RoofChange::Pitch(99.), 1);
        assert_eq!(s.shared_roof_value(Field::Pitch).unwrap(), "");
        let first = s.doc().object(ids[0]).unwrap();
        assert_eq!(field_value(first, Field::Pitch, UnitSystem::Metric), "60°");

        use {Covering::*, RoofStyle::*};
        s.set_roofs(&ids[1..], RoofChange::Covering(Metal), 1);
        s.set_roofs(&ids, RoofChange::Style(Flat), 1);
        assert_eq!(
            ids.iter().map(|i| style(&s, *i)).collect::<Vec<_>>(),
            [(Flat, Felt), (Flat, Metal)]
        );
        assert_eq!(s.shared_roof_value(Field::Pitch), None);
        s.set_roofs(&ids, RoofChange::Covering(Slate), 1);
        assert_eq!(style(&s, ids[0]), (Flat, Felt), "slate can't lie flat");
        s.set_roofs(&ids, RoofChange::Style(Hip), 1);
        assert_eq!(
            ids.iter().map(|i| style(&s, *i)).collect::<Vec<_>>(),
            [(Hip, Tiles), (Hip, Metal)]
        );
    }

    #[test]
    fn turn_the_ridge() {
        let mut s = house(&PLAIN);
        let ids = roof(&mut s, 2000., 2000.);
        let was = at(&s, ids[0]);
        s.set_roofs(&ids, RoofChange::TurnRidge, 1);
        assert_eq!(at(&s, ids[0]), (was.0, 6300., 8300., 90.));
    }

    #[test]
    fn facts_are_for_those_picked() {
        let mut s = house(&L);
        let ids = roof(&mut s, 2000., 2000.);
        let all = facts(s.doc(), &ids);
        // 2.50 m walls and half of 6.30 m at 35°
        assert!((all.top - (2500. + 3150. * 35f64.to_radians().tan())).abs() < 1e-6);
        let plan = 8.3 * 6.3 + 3.3 * 3.0;
        let with_eaves = all.area / 1e6 * 35f64.to_radians().cos();
        assert!(with_eaves > plan && with_eaves < plan * 1.3, "{with_eaves}");
        let one: f64 = ids.iter().map(|i| facts(s.doc(), &[*i]).area).sum();
        assert!((one - all.area).abs() < 1.);
    }

    #[test]
    fn drawn_as_lines() {
        let mut s = house(&L);
        let ids = roof(&mut s, 2000., 2000.);
        let items = s.plan_items(&ids);
        let mine: Vec<_> = items.iter().filter(|i| ids.contains(&i.id)).collect();
        assert_eq!(mine.len(), 4);
        assert!(
            mine.iter()
                .all(|i| i.fill.is_none() && i.class.starts_with("roof"))
        );
        assert_eq!(mine.iter().filter(|i| i.selected).count(), 2);
        let first = items.iter().position(|i| ids.contains(&i.id)).unwrap();
        assert_eq!(first + 4, items.len(), "over everything else");
        // hidden, or looked at from the garden: not there
        let mut layer = s
            .doc()
            .layers
            .iter()
            .find(|l| l.name == "Roof")
            .unwrap()
            .clone();
        s.set_part(Part::Garden);
        assert!(s.plan_items(&[]).iter().all(|i| !ids.contains(&i.id)));
        s.set_part(Part::House);
        layer.visible = false;
        assert!(s.execute(Command::UpsertLayer { layer }, 1));
        assert!(s.plan_items(&[]).iter().all(|i| !ids.contains(&i.id)));
        assert!(shown_roofs(s.doc()).is_empty());
    }

    #[test]
    fn nothing_in_the_garden_lines_up_with_a_roof() {
        let mut s = house(&PLAIN);
        roof(&mut s, 2000., 2000.);
        s.set_part(Part::Garden);
        // the corner of the overhang
        let near = s.snap_point(p(-452., -448.), NO, &[]);
        assert_ne!(near.point, p(-450., -450.));
        assert!(near.kind != loma_core::query::SnapKind::Vertex);
    }

    #[test]
    fn clicks_go_through() {
        let mut s = house(&L);
        let sofa = furniture()
            .into_iter()
            .find(|f| f.name.contains("ofa"))
            .unwrap();
        s.set_tool(ToolKind::Furniture(sofa));
        click(&mut s, p(5500., 1500.), ALT);
        let sofa = s.selection[0];
        s.set_tool(house_tool(HouseTool::Door));
        click(&mut s, p(8000., 4000.), ALT);
        let door = s.selection[0];
        roof(&mut s, 2000., 2000.);
        let kind = |s: &EditorState| s.doc().object(s.selection[0]).unwrap().kind.clone();
        for (at, what) in [
            (p(5500., 1500.), "sofa"),
            (p(8000., 4000.), "door"),
            (p(4000., 0.), "wall"),
            (p(6500., 4500.), "room"),
        ] {
            s.selection.clear();
            click(&mut s, at, NO);
            let ok = match what {
                "sofa" => s.selection == [sofa],
                "door" => s.selection == [door],
                "wall" => matches!(kind(&s), ObjectKind::Wall { .. }),
                _ => matches!(kind(&s), ObjectKind::Room { .. }),
            };
            assert!(ok, "{what}: {:?}", kind(&s));
        }
        // and the eaves pick the roof
        click(&mut s, p(5000., -450.), NO);
        assert!(matches!(kind(&s), ObjectKind::Roof { .. }));
    }

    #[test]
    fn marquee_needs_the_whole_piece() {
        let mut s = house(&PLAIN);
        let ids = roof(&mut s, 2000., 2000.);
        s.selection.clear();
        drag(&mut s, p(-900., -900.), p(8300., 9000.), ALT);
        assert!(!s.selection.contains(&ids[0]), "its overhang sticks out");
        drag(&mut s, p(-900., -900.), p(8600., 9000.), ALT);
        assert!(s.selection.contains(&ids[0]));
    }

    #[test]
    fn handles_on_a_piece() {
        let mut s = house(&PLAIN);
        let id = roof(&mut s, 2000., 2000.)[0];
        let kinds: Vec<_> = s.handles().iter().map(|h| h.kind).collect();
        use HandleKind::*;
        assert_eq!(kinds, [Side(0), Side(1), Side(2), Side(3), Rotate]);
        let handle = |s: &EditorState, k| s.handles().iter().find(|h| h.kind == k).unwrap().at;
        // the end to the right, pulled out
        let right = (s.handles().into_iter().filter(|h| h.kind != Rotate))
            .max_by(|a, b| a.at.x.total_cmp(&b.at.x))
            .unwrap();
        drag(&mut s, right.at, right.at + Vec2::new(2003., 700.), NO);
        assert_eq!(at(&s, id), (p(5000., 3000.), 10_300., 6300., 0.));
        // and back near the wall's face, where it stays
        let from = handle(&s, right.kind);
        drag(&mut s, from, from - Vec2::new(1960., 0.), NO);
        assert_eq!(at(&s, id), (p(4000., 3000.), 8300., 6300., 0.));
        // never under half a metre
        let from = handle(&s, right.kind);
        drag(&mut s, from, from - Vec2::new(20_000., 0.), NO);
        assert_eq!(at(&s, id).1, 500.);
        assert!(s.undo(1));
        let from = handle(&s, Rotate);
        let around = Vec2::new(-(from.y - 3000.), from.x - 4000.);
        drag(
            &mut s,
            from,
            p(4000., 3000.) + around + Vec2::new(300., 0.),
            SHIFT,
        );
        assert_eq!(at(&s, id).3, 90.);
    }

    #[test]
    fn its_numbers() {
        let mut s = house(&PLAIN);
        let id = roof(&mut s, 2000., 2000.)[0];
        let get = |s: &EditorState, f, units| field_value(s.doc().object(id).unwrap(), f, units);
        let m = UnitSystem::Metric;
        use Field::*;
        assert_eq!(
            inspector_fields(&s.doc().object(id).unwrap().kind),
            [Name, Pitch, Overhang, Length, Width, Rotation]
        );
        assert_eq!(get(&s, Length, m), "8.30 m");
        assert_eq!(get(&s, Overhang, UnitSystem::Imperial), "11 3/4\"");
        s.edit_roofs(Overhang, "0", 1).unwrap();
        assert_eq!(get(&s, Overhang, m), "0 cm");
        s.edit_roofs(Overhang, "3 m", 1).unwrap();
        assert_eq!(get(&s, Overhang, m), "1.00 m", "brought into range");
        assert_eq!(s.edit_roofs(Pitch, "steep", 1), Err(FieldError::NotAnAngle));
        s.edit_roofs(Pitch, "2", 1).unwrap();
        assert_eq!(get(&s, Pitch, m), "5°");
    }

    #[test]
    fn a_hidden_roof_layer_is_left_alone() {
        let mut s = house(&PLAIN);
        roof(&mut s, 2000., 2000.);
        let mut layer = s
            .doc()
            .layers
            .iter()
            .find(|l| l.name == "Roof")
            .unwrap()
            .clone();
        layer.locked = true;
        assert!(s.execute(
            Command::UpsertLayer {
                layer: layer.clone()
            },
            1
        ));
        s.set_tool(ToolKind::Roof);
        drag(&mut s, p(20_000., 0.), p(25_000., 4000.), NO);
        assert_ne!(s.doc().object(s.selection[0]).unwrap().layer, layer.id);
    }

    #[test]
    fn pointing_is_quick_in_a_big_house() {
        let mut s = state_with(vec![plant_at(-5000., 0., 500.)]);
        s.set_part(Part::House);
        // rooms in a row behind each other: 100 walls on each of 3 floors
        for floor in 0..3 {
            if floor > 0 {
                assert!(s.add_floor(1));
                continue;
            }
            walls(
                &mut s,
                &[(0., 0.), (40_000., 0.), (40_000., 12_000.), (0., 12_000.)],
            );
            for i in 1..49 {
                let x = f64::from(i) * 816.;
                s.set_tool(house_tool(HouseTool::InteriorWall));
                click(&mut s, p(x, 0.), ALT);
                click(&mut s, p(x, 12_000.), ALT);
                s.handle(Input::Key(Key::Enter, NO), 1);
            }
        }
        s.set_tool(ToolKind::Roof);
        let t = std::time::Instant::now();
        for i in 0..10 {
            s.handle(Input::Move(p(2000. + f64::from(i) * 50., 2000.), NO), 1);
        }
        let each = t.elapsed() / 10;
        println!("{each:?}");
        assert!(!s.preview().shapes.is_empty());
        let limit = if cfg!(debug_assertions) { 500 } else { 25 };
        assert!(each.as_millis() < limit, "{each:?}");
    }
}
