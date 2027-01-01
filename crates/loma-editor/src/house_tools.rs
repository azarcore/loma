//! House tools in the editor: placing walls, doors, windows, rooms and
//! furniture on the House layer, sliding openings, and furniture handles.

use kurbo::Vec2;
use loma_core::command::Command;
use loma_core::geometry::Point;
use loma_core::model::{HOUSE_LAYER, Layer, LayerId, Object, ObjectId, ObjectKind, OpeningKind};
use loma_core::query::opening_span;

use crate::catalog::FurnitureDef;
use crate::draw::snapped;
use crate::handles::{Corner, Handle, HandleKind};
use crate::house::place_on_wall;
use crate::render::{RenderShape, outline};
use crate::rooms::{room_in, room_kind, space_at};
use crate::state::EditorState;
use crate::strings::EN;
use crate::tools::{Input, Preview};

/// Rotation step for furniture with Shift held (degrees).
const FURNITURE_STEP_DEG: f64 = 15.0;

/// The House layer to put a new house object on, and the command that makes
/// it if there is none yet. A hidden or locked House layer isn't used: the
/// object goes on the active layer instead.
fn house_layer(s: &EditorState) -> (LayerId, Option<Command>) {
    layer_called(s, HOUSE_LAYER)
}

/// [`house_layer`] for any name.
pub(crate) fn layer_called(s: &EditorState, name: &str) -> (LayerId, Option<Command>) {
    match s.doc().layers.iter().find(|l| l.name == name) {
        Some(l) if l.visible && !l.locked => (l.id, None),
        Some(_) => (s.active_layer_id(), None),
        None => {
            let layer = Layer {
                id: LayerId::new(),
                name: name.into(),
                visible: true,
                locked: false,
            };
            (layer.id, Some(Command::UpsertLayer { layer }))
        }
    }
}

/// Draw a run of walls through `points` (back to the first when `closed`):
/// one wall per straight piece, in one undo step, all selected.
pub(crate) fn insert_walls(
    s: &mut EditorState,
    points: &[Point],
    closed: bool,
    thickness: f64,
    height: f64,
    now_ms: i64,
) {
    let (layer, make) = house_layer(s);
    // a house with floors has walls as high as the floor
    let height = if s.doc().storeys.is_empty() {
        height
    } else {
        s.doc().ceiling(s.floor())
    };
    let back = closed.then(|| (points[points.len() - 1], points[0]));
    let walls: Vec<Object> = points
        .windows(2)
        .map(|w| (w[0], w[1]))
        .chain(back)
        .map(|(start, end)| {
            let kind = ObjectKind::Wall {
                start,
                end,
                thickness,
                height,
            };
            Object::new(crate::objects::default_name(&kind), kind, layer)
        })
        .collect();
    let ids = walls.iter().map(|w| w.id).collect();
    let top = s.doc().objects.len();
    let inserts = walls
        .into_iter()
        .enumerate()
        .map(|(i, object)| Command::Insert {
            object,
            index: top + i,
        });
    let commands = make.into_iter().chain(inserts).collect();
    if s.execute(Command::Batch { commands }, now_ms) {
        s.selection = ids;
    }
}

/// Add a house object (on the House layer, made in the same undo step if
/// needed). Rooms are floors: they go under the walls, doors and furniture.
pub(crate) fn insert_house(
    s: &mut EditorState,
    kind: ObjectKind,
    name: &str,
    now_ms: i64,
) -> Option<ObjectId> {
    let (layer, make) = house_layer(s);
    let objects = &s.doc().objects;
    let index = if matches!(kind, ObjectKind::Room { .. }) {
        objects
            .iter()
            .position(|o| o.kind.is_house() && !matches!(o.kind, ObjectKind::Room { .. }))
            .unwrap_or(objects.len())
    } else {
        objects.len()
    };
    let object = Object::new(name, kind, layer);
    let id = object.id;
    let insert = Command::Insert { object, index };
    let cmd = match make {
        Some(make) => Command::Batch {
            commands: vec![make, insert],
        },
        None => insert,
    };
    s.execute(cmd, now_ms).then_some(id)
}

fn span_line(doc: &loma_core::model::Document, kind: &ObjectKind) -> Option<RenderShape> {
    opening_span(doc, kind).map(|sp| RenderShape::Line {
        from: sp.a,
        to: sp.b,
    })
}

/// Door and window tools: hover shows where it would go; a click on a wall
/// places it (and selects it); elsewhere nothing happens.
pub(crate) fn opening_tool(
    s: &mut EditorState,
    input: Input,
    now_ms: i64,
    kind: OpeningKind,
    width: f64,
) {
    let at_point = |s: &EditorState, p: Point| {
        place_on_wall(&s.view(), p, width).map(|on| ObjectKind::Opening { on, width, kind })
    };
    match input {
        Input::Move(p, _) => {
            s.preview = Preview {
                shapes: at_point(s, p)
                    .and_then(|k| span_line(s.doc(), &k))
                    .into_iter()
                    .collect(),
                ..Preview::default()
            };
        }
        Input::Up(p, _) => {
            if let Some(k) = at_point(s, p) {
                let name = crate::objects::default_name(&k);
                if let Some(id) = insert_house(s, k, name, now_ms) {
                    s.selection = vec![id];
                }
            }
        }
        _ => {}
    }
}

/// Fill-room tool: a click inside walls makes a room that follows them.
pub(crate) fn fill_tool(s: &mut EditorState, input: Input, now_ms: i64) {
    if let Input::Up(p, _) = input {
        let space = space_at(&s.view(), p);
        match space {
            Some(space) => {
                let id = room_in(&s.view(), &space).or_else(|| {
                    let kind = room_kind(&s.view(), s.floor(), &space, Some(p));
                    insert_house(s, kind, EN.kind_room, now_ms)
                });
                if let Some(id) = id {
                    s.selection = vec![id];
                }
            }
            None => s.notice = Some(EN.room_not_enclosed),
        }
    }
}

/// Furniture tool: a click places the piece centred there (and keeps the tool).
pub(crate) fn furniture_tool(s: &mut EditorState, input: Input, now_ms: i64, def: &FurnitureDef) {
    match input {
        Input::Move(p, m) => {
            let at = snapped(s, p, m);
            s.preview.shapes = vec![outline(&def.kind_at(at))];
        }
        Input::Up(p, m) => {
            let at = snapped(s, p, m);
            if let Some(id) = insert_house(s, def.kind_at(at), def.name, now_ms) {
                s.selection = vec![id];
            }
        }
        _ => {}
    }
}

/// Unit vectors along a furniture piece's width and depth.
fn axes(rotation: f64) -> (Vec2, Vec2) {
    let (sn, c) = rotation.to_radians().sin_cos();
    (Vec2::new(c, sn), Vec2::new(-sn, c))
}

/// Resize handles on a piece's corners and a rotate handle behind it.
pub(crate) fn furniture_handles(kind: &ObjectKind, rotate_offset: f64) -> Vec<Handle> {
    let (
        Some(corners),
        ObjectKind::Furniture {
            center,
            depth,
            rotation,
            ..
        },
    ) = (kind.furniture_corners(), kind)
    else {
        return Vec::new();
    };
    let (_, w) = axes(*rotation);
    let mut h: Vec<Handle> = Corner::ALL
        .into_iter()
        .zip(corners)
        .map(|(c, at)| Handle {
            kind: HandleKind::Resize(c),
            at,
        })
        .collect();
    h.push(Handle {
        kind: HandleKind::Rotate,
        at: *center - w * (depth / 2.0 + rotate_offset),
    });
    h
}

/// A piece with handle `handle` dragged to `target` (`at` is where the
/// handle was). Resizing keeps the opposite corner; Shift snaps rotation.
pub(crate) fn reshape_furniture(
    kind: &ObjectKind,
    handle: HandleKind,
    at: Point,
    target: Point,
    shift: bool,
    min: f64,
) -> Option<ObjectKind> {
    let corners = kind.furniture_corners()?;
    let mut out = kind.clone();
    let ObjectKind::Furniture {
        center,
        width,
        depth,
        rotation,
        ..
    } = &mut out
    else {
        return None;
    };
    match handle {
        HandleKind::Resize(c) => {
            let i = Corner::ALL.iter().position(|x| *x == c)?;
            let anchor = corners[(i + 2) % 4];
            let (u, w) = axes(*rotation);
            let v = target - anchor;
            let (a, b) = (v.dot(u), v.dot(w));
            *width = a.abs().max(min);
            *depth = b.abs().max(min);
            *center = anchor + (u * a.signum() * *width + w * b.signum() * *depth) / 2.0;
        }
        HandleKind::Rotate => {
            let turn = ((target - *center).atan2() - (at - *center).atan2()).to_degrees();
            let mut r = *rotation + turn;
            if shift {
                r = (r / FURNITURE_STEP_DEG).round() * FURNITURE_STEP_DEG;
            }
            let r = loma_core::model::normalize_degrees(r);
            *rotation = if (r - 360.0).abs() < 1e-9 { 0.0 } else { r };
        }
        _ => return None,
    }
    out.is_finite().then_some(out)
}

#[cfg(test)]
mod tests {
    use crate::catalog::{HouseTool, furniture, house_tool};
    use crate::house::room_area;
    use crate::objects::object_bounds;
    use crate::state::Mode;
    use crate::strings::EN;
    use crate::test_util::{NO, click, state_with};
    use crate::tools::{Input, Key, Modifiers, ToolKind};
    use kurbo::Rect;
    use loma_core::geometry::{Point, Shape};
    use loma_core::model::{HOUSE_LAYER, ObjectKind};

    /// An editor working on the house.
    fn house_state(kinds: Vec<ObjectKind>) -> crate::state::EditorState {
        let mut s = state_with(kinds);
        s.set_part(crate::part::Part::House);
        s
    }

    const ALT: Modifiers = Modifiers {
        shift: false,
        alt: true,
        ctrl: false,
    };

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

    fn outer() -> Vec<ObjectKind> {
        run_of(
            &[(0., 0.), (5000., 0.), (5000., 4000.), (0., 4000.)],
            true,
            300.,
        )
    }

    fn drag(s: &mut crate::state::EditorState, from: Point, to: Point, m: Modifiers) {
        s.handle(Input::Down(from, m), 1);
        s.handle(Input::Move(from.midpoint(to), m), 1);
        s.handle(Input::Move(to, m), 1);
        s.handle(Input::Up(to, m), 1);
    }

    fn kinds(s: &crate::state::EditorState, f: fn(&ObjectKind) -> bool) -> Vec<&ObjectKind> {
        s.doc()
            .objects
            .iter()
            .map(|o| &o.kind)
            .filter(|k| f(k))
            .collect()
    }

    #[test]
    fn the_first_wall_makes_a_house_layer_in_the_same_step() {
        let mut s = house_state(vec![]);
        s.set_tool(house_tool(HouseTool::ExteriorWall));
        click(&mut s, Point::new(0., 0.), NO);
        click(&mut s, Point::new(4000., 0.), NO);
        s.handle(Input::Key(Key::Enter, NO), 1);
        let d = s.doc();
        assert_eq!(d.objects.len(), 1);
        let layer = d.layer(d.objects[0].layer).unwrap();
        assert_eq!(layer.name, HOUSE_LAYER);
        assert!(
            matches!(d.objects[0].kind, ObjectKind::Wall { thickness, height, .. } if thickness == 300. && height == 2500.)
        );
        assert!(s.undo(2));
        assert_eq!(s.doc().objects.len(), 0);
        assert_eq!(s.doc().layers.len(), 1);
        // a second wall reuses the layer
        s.set_tool(house_tool(HouseTool::InteriorWall));
        for p in [(0., 0.), (1000., 0.)] {
            click(&mut s, Point::new(p.0, p.1), NO);
        }
        s.handle(Input::Key(Key::Enter, NO), 1);
        s.set_tool(house_tool(HouseTool::InteriorWall));
        for p in [(0., 1000.), (1000., 1000.)] {
            click(&mut s, Point::new(p.0, p.1), NO);
        }
        s.handle(Input::Key(Key::Enter, NO), 1);
        assert_eq!(s.doc().layers.len(), 2);
        assert!(
            matches!(s.doc().objects[1].kind, ObjectKind::Wall { thickness, .. } if thickness == 100.)
        );
    }

    #[test]
    fn a_wall_closes_on_its_first_point() {
        let mut s = house_state(vec![]);
        s.set_tool(house_tool(HouseTool::ExteriorWall));
        for p in [(0., 0.), (4000., 0.), (4000., 3000.), (0., 3000.), (0., 0.)] {
            click(&mut s, Point::new(p.0, p.1), NO);
        }
        let ends: Vec<_> = kinds(&s, |k| matches!(k, ObjectKind::Wall { .. }))
            .into_iter()
            .map(|k| match k {
                ObjectKind::Wall { start, end, .. } => (*start, *end),
                k => panic!("{k:?}"),
            })
            .collect();
        let p = Point::new;
        assert_eq!(
            ends,
            [
                (p(0., 0.), p(4000., 0.)),
                (p(4000., 0.), p(4000., 3000.)),
                (p(4000., 3000.), p(0., 3000.)),
                (p(0., 3000.), p(0., 0.)),
            ]
        );
    }

    #[test]
    fn doors_go_on_walls_only() {
        let mut s = house_state(vec![wall((0., 0.), (4000., 0.), 200.)]);
        s.set_tool(house_tool(HouseTool::Door));
        click(&mut s, Point::new(2000., 3000.), NO);
        assert_eq!(s.doc().objects.len(), 1);
        click(&mut s, Point::new(2000., 50.), NO);
        let w = s.doc().objects[0].id;
        assert!(matches!(
            &s.doc().objects[1].kind,
            ObjectKind::Opening { on, width, .. } if on.wall == w && on.at == 2000. && *width == 800.
        ));
        assert_eq!(s.selection, vec![s.doc().objects[1].id]);
        s.set_tool(house_tool(HouseTool::Window));
        click(&mut s, Point::new(3900., 0.), NO);
        assert!(
            matches!(&s.doc().objects[2].kind, ObjectKind::Opening { on, width, .. } if on.at == 3400. && *width == 1200.)
        );
    }

    #[test]
    fn fill_room_inside_walls_and_says_so_outside() {
        let mut s = house_state(outer());
        s.set_tool(house_tool(HouseTool::FillRoom));
        click(&mut s, Point::new(8000., 2000.), NO);
        assert_eq!(s.notice(), Some(EN.room_not_enclosed));
        assert_eq!(s.doc().objects.len(), 4);
        click(&mut s, Point::new(2500., 2000.), NO);
        assert_eq!(s.notice(), None);
        // a floor goes under the walls
        let ObjectKind::Room {
            shape,
            height,
            seed,
            ..
        } = &s.doc().objects[0].kind
        else {
            panic!("room not at the bottom: {:?}", s.doc().objects[0].kind)
        };
        assert_eq!(*height, 2500.);
        assert_eq!(*seed, Some(Point::new(2500., 2000.)));
        assert!((room_area(shape, &[]) - 4700. * 3700.).abs() < 4700. * 3700. * 0.005);
    }

    #[test]
    fn moving_a_wall_carries_doors_and_rooms_in_one_undo_step() {
        let mut kinds_in = outer();
        kinds_in.push(wall((2500., 150.), (2500., 3850.), 100.));
        let mut s = house_state(kinds_in);
        s.set_tool(house_tool(HouseTool::FillRoom));
        click(&mut s, Point::new(1000., 2000.), NO);
        click(&mut s, Point::new(4000., 2000.), NO);
        s.set_tool(house_tool(HouseTool::Door));
        click(&mut s, Point::new(2500., 1000.), NO);
        s.set_tool(ToolKind::Select);
        let before = s.doc().objects.clone();
        // grab the interior wall away from its door
        drag(
            &mut s,
            Point::new(2500., 3000.),
            Point::new(3000., 3000.),
            ALT,
        );
        let areas: Vec<f64> = kinds(&s, |k| matches!(k, ObjectKind::Room { .. }))
            .into_iter()
            .map(|k| match k {
                ObjectKind::Room { shape, holes, .. } => room_area(shape, holes),
                _ => 0.,
            })
            .collect();
        assert!(
            (areas[0] - 2800. * 3700.).abs() < 2800. * 3700. * 0.005,
            "{areas:?}"
        );
        assert!(
            (areas[1] - 1800. * 3700.).abs() < 1800. * 3700. * 0.005,
            "{areas:?}"
        );
        let after = s.doc().objects.clone();
        assert_ne!(after, before);
        assert!(s.undo(2));
        assert_eq!(
            s.doc().objects.iter().map(|o| &o.kind).collect::<Vec<_>>(),
            before.iter().map(|o| &o.kind).collect::<Vec<_>>()
        );
        assert!(s.redo(3));
        assert_eq!(
            s.doc().objects.iter().map(|o| &o.kind).collect::<Vec<_>>(),
            after.iter().map(|o| &o.kind).collect::<Vec<_>>()
        );
    }

    #[test]
    fn dragging_a_door_slides_it_along_its_wall() {
        let mut s = house_state(vec![wall((0., 0.), (4000., 0.), 200.)]);
        s.set_tool(house_tool(HouseTool::Door));
        click(&mut s, Point::new(1000., 0.), NO);
        s.set_tool(ToolKind::Select);
        drag(&mut s, Point::new(1000., 0.), Point::new(2000., 700.), ALT);
        let w = s.doc().objects[0].kind.clone();
        assert_eq!(w, wall((0., 0.), (4000., 0.), 200.));
        assert!(
            matches!(&s.doc().objects[1].kind, ObjectKind::Opening { on, .. } if on.at == 2000.)
        );
        // never past the end
        drag(&mut s, Point::new(2000., 0.), Point::new(9000., 0.), ALT);
        assert!(
            matches!(&s.doc().objects[1].kind, ObjectKind::Opening { on, .. } if on.at == 3600.)
        );
    }

    #[test]
    fn an_opening_too_wide_for_its_wall_is_refused() {
        let mut s = house_state(vec![wall((0., 0.), (1000., 0.), 200.)]);
        s.set_tool(house_tool(HouseTool::Window));
        click(&mut s, Point::new(500., 0.), NO);
        assert_eq!(
            s.doc().objects.len(),
            1,
            "1200 window can't fit a 1000 wall"
        );
        s.set_tool(house_tool(HouseTool::Door));
        click(&mut s, Point::new(500., 0.), NO);
        let mut o = s.doc().objects[1].clone();
        if let ObjectKind::Opening { width, .. } = &mut o.kind {
            *width = 1500.;
        }
        assert!(s.replace_object(o, 2).is_err());
    }

    #[test]
    fn furniture_is_placed_centred_and_its_bounds_turn_with_it() {
        let mut s = house_state(vec![]);
        let sofa = furniture().into_iter().find(|f| f.id == "sofa-3").unwrap();
        s.set_tool(ToolKind::Furniture(sofa));
        click(&mut s, Point::new(1000., 1000.), NO);
        assert!(matches!(s.tool(), ToolKind::Furniture(_)));
        let o = &s.doc().objects[0];
        assert_eq!(o.name, sofa.name);
        assert!(
            matches!(&o.kind, ObjectKind::Furniture { center, width, depth, .. } if *center == Point::new(1000., 1000.) && *width == 2100. && *depth == 900.)
        );
        let turned = ObjectKind::Furniture {
            catalog_id: "x".into(),
            center: Point::ZERO,
            width: 2000.,
            depth: 1000.,
            height: 800.,
            rotation: 90.,
        };
        let b = object_bounds(&turned);
        assert!(
            (b.x0 + 500.).abs() < 1e-6 && (b.y1 - 1000.).abs() < 1e-6,
            "{b:?}"
        );
        let _ = Rect::ZERO;
    }

    #[test]
    fn furniture_resizes_in_its_own_frame_and_rotates() {
        let turned = ObjectKind::Furniture {
            catalog_id: "x".into(),
            center: Point::ZERO,
            width: 2000.,
            depth: 1000.,
            height: 800.,
            rotation: 90.,
        };
        let mut s = house_state(vec![turned]);
        s.selection = vec![s.doc().objects[0].id];
        let handles = s.handles();
        // corner at local (+w/2, +d/2) is at (-500, 1000) when turned 90°
        let h = handles
            .iter()
            .find(|h| h.at.distance(Point::new(-500., 1000.)) < 1e-6)
            .expect("a handle at the turned corner");
        drag(&mut s, h.at, Point::new(-700., 1500.), ALT);
        let ObjectKind::Furniture {
            width,
            depth,
            rotation,
            center,
            ..
        } = &s.doc().objects[0].kind
        else {
            unreachable!()
        };
        assert!(
            (width - 2500.).abs() < 1e-6 && (depth - 1200.).abs() < 1e-6,
            "{width} {depth}"
        );
        assert_eq!(*rotation, 90.);
        assert!(
            center.distance(Point::new(-100., 250.)) < 1e-6,
            "{center:?}"
        );
        let rot = s
            .handles()
            .into_iter()
            .find(|h| h.kind == crate::handles::HandleKind::Rotate)
            .unwrap();
        let c = Point::new(-100., 250.);
        let r = rot.at.distance(c);
        // the handle sits on the piece's back side: at +x of the centre when turned 90°
        assert!((rot.at.y - c.y).abs() < 1e-6 && rot.at.x > c.x);
        drag(&mut s, rot.at, Point::new(c.x, c.y + r), ALT);
        let ObjectKind::Furniture { rotation, .. } = &s.doc().objects[0].kind else {
            unreachable!()
        };
        assert!((rotation - 180.).abs() < 1e-6, "{rotation}");
    }

    #[test]
    fn garden_mode_cant_change_the_house() {
        let mut s = house_state(outer());
        s.set_tool(house_tool(HouseTool::FillRoom));
        s.set_mode(Mode::Garden);
        click(&mut s, Point::new(2500., 2000.), NO);
        assert_eq!(s.doc().objects.len(), 4);
    }

    #[test]
    fn moving_a_filled_room_moves_where_it_was_filled_from() {
        let room = ObjectKind::Room {
            shape: Shape::rect(Point::ZERO, 1000., 1000.),
            holes: vec![],
            floor: loma_core::model::FloorFinish::Wood,
            height: 2500.,
            seed: Some(Point::new(500., 500.)),
        };
        let moved = crate::objects::translate_kind(&room, kurbo::Vec2::new(3000., 0.));
        assert!(
            matches!(moved, ObjectKind::Room { seed: Some(p), .. } if p == Point::new(3500., 500.))
        );
    }

    #[test]
    fn duplicating_a_door_or_a_wall_with_its_door() {
        let mut s = house_state(vec![wall((0., 0.), (6000., 0.), 200.)]);
        s.set_tool(house_tool(HouseTool::Door));
        click(&mut s, Point::new(2000., 0.), NO);
        s.set_tool(ToolKind::Select);
        let (w, door) = (s.doc().objects[0].id, s.doc().objects[1].id);
        s.selection = vec![door];
        s.duplicate_selection(2);
        let ats: Vec<f64> = kinds(&s, |k| matches!(k, ObjectKind::Opening { .. }))
            .into_iter()
            .map(|k| match k {
                ObjectKind::Opening { on, .. } => on.at,
                _ => 0.,
            })
            .collect();
        assert_eq!(ats.len(), 2);
        assert_ne!(ats[0], ats[1], "the copy sits beside the original");
        // wall and door together: the copy's door is on the copied wall
        s.selection = vec![w, door];
        s.duplicate_selection(3);
        let new_wall = s
            .selection
            .iter()
            .copied()
            .find(|id| matches!(s.doc().object(*id).unwrap().kind, ObjectKind::Wall { .. }))
            .unwrap();
        let new_door = s
            .selection
            .iter()
            .copied()
            .find(|id| {
                matches!(
                    s.doc().object(*id).unwrap().kind,
                    ObjectKind::Opening { .. }
                )
            })
            .unwrap();
        assert!(
            matches!(s.doc().object(new_door).unwrap().kind, ObjectKind::Opening { on, .. } if on.wall == new_wall && on.at == 2000.)
        );
    }

    #[test]
    fn aligning_a_wall_with_its_door_ignores_the_door() {
        let mut s = house_state(vec![wall((5000., 1000.), (9000., 1000.), 200.)]);
        s.set_tool(house_tool(HouseTool::Door));
        click(&mut s, Point::new(7000., 1000.), NO);
        s.selection = s.doc().objects.iter().map(|o| o.id).collect();
        s.align_selection(crate::layers::Align::Left, 2);
        assert_eq!(
            s.doc().objects[0].kind,
            wall((5000., 1000.), (9000., 1000.), 200.)
        );
    }

    /// The ends of every wall, in order.
    fn wall_ends(s: &crate::state::EditorState) -> Vec<((f64, f64), (f64, f64))> {
        kinds(s, |k| matches!(k, ObjectKind::Wall { .. }))
            .into_iter()
            .map(|k| match k {
                ObjectKind::Wall { start, end, .. } => ((start.x, start.y), (end.x, end.y)),
                _ => unreachable!(),
            })
            .collect()
    }

    fn draw(s: &mut crate::state::EditorState, points: &[(f64, f64)]) {
        s.set_tool(house_tool(HouseTool::ExteriorWall));
        for p in points {
            click(s, Point::new(p.0, p.1), NO);
        }
        s.handle(Input::Key(Key::Enter, NO), 1);
    }

    #[test]
    fn drawing_a_chain_makes_one_wall_per_piece_in_one_undo_step() {
        let mut s = house_state(vec![]);
        draw(
            &mut s,
            &[(0., 0.), (4000., 0.), (4000., 3000.), (8000., 3000.)],
        );
        assert_eq!(
            wall_ends(&s),
            [
                ((0., 0.), (4000., 0.)),
                ((4000., 0.), (4000., 3000.)),
                ((4000., 3000.), (8000., 3000.)),
            ]
        );
        assert_eq!(s.selection.len(), 3, "the new run is selected");
        assert_eq!(s.tool(), &ToolKind::Select);
        assert!(s.undo(2));
        assert!(s.doc().objects.is_empty() && s.doc().layers.len() == 1);
        assert!(!s.can_undo());
    }

    #[test]
    fn double_click_selects_the_connected_run() {
        let mut k = outer();
        k.push(wall((2500., 150.), (2500., 3850.), 100.)); // tees into two of them
        k.push(wall((9000., 0.), (9000., 3000.), 100.)); // on its own
        let mut s = house_state(k);
        let ids: Vec<_> = s.doc().objects.iter().map(|o| o.id).collect();
        let at = Point::new(2000., 0.);
        click(&mut s, at, NO);
        assert_eq!(s.selection, vec![ids[0]], "one click, one wall");
        click(&mut s, at, NO);
        s.handle(Input::DoubleClick(at, NO), 1);
        let mut got = s.selection.clone();
        got.sort();
        let mut want = ids[..5].to_vec();
        want.sort();
        assert_eq!(got, want);
        assert!(!s.node_mode());
        // and the whole run moves together
        drag(&mut s, at, Point::new(2000., 1000.), ALT);
        let ends = wall_ends(&s);
        assert_eq!(ends[0], ((0., 1000.), (5000., 1000.)));
        assert_eq!(ends[4], ((2500., 1150.), (2500., 4850.)));
        assert_eq!(ends[5], ((9000., 0.), (9000., 3000.)));
    }

    #[test]
    fn a_selected_wall_has_a_handle_at_each_end_and_its_corner_follows() {
        let mut s = house_state(outer());
        let ids: Vec<_> = s.doc().objects.iter().map(|o| o.id).collect();
        s.selection = vec![ids[0]];
        let at: Vec<_> = s.handles().iter().map(|h| h.at).collect();
        assert_eq!(at, [Point::new(0., 0.), Point::new(5000., 0.)]);
        let before = s.doc().objects.clone();
        // drag the top-right corner out: both walls there go with it
        drag(&mut s, Point::new(5000., 0.), Point::new(6000., -500.), ALT);
        assert_eq!(
            wall_ends(&s),
            [
                ((0., 0.), (6000., -500.)),
                ((6000., -500.), (5000., 4000.)),
                ((5000., 4000.), (0., 4000.)),
                ((0., 4000.), (0., 0.)),
            ]
        );
        assert_eq!(s.selection, vec![ids[0]]);
        assert!(s.undo(3), "in one step");
        assert_eq!(s.doc().objects.len(), before.len());
        assert_eq!(wall_ends(&s)[1], ((5000., 0.), (5000., 4000.)));
    }

    #[test]
    fn a_locked_neighbour_stays_when_a_corner_is_dragged() {
        let mut s = house_state(outer());
        let mut n = s.doc().objects[1].clone();
        n.locked = true;
        s.replace_object(n, 1).unwrap();
        s.selection = vec![s.doc().objects[0].id];
        drag(&mut s, Point::new(5000., 0.), Point::new(6000., 0.), ALT);
        assert_eq!(wall_ends(&s)[0], ((0., 0.), (6000., 0.)));
        assert_eq!(wall_ends(&s)[1], ((5000., 0.), (5000., 4000.)));
    }

    #[test]
    fn moving_one_wall_keeps_the_house_closed() {
        let mut s = house_state(outer());
        s.set_tool(house_tool(HouseTool::Door));
        click(&mut s, Point::new(5000., 2000.), NO); // on a neighbour
        s.set_tool(house_tool(HouseTool::FillRoom));
        click(&mut s, Point::new(2500., 2000.), NO);
        s.set_tool(ToolKind::Select);
        s.selection.clear();
        let door = |s: &crate::state::EditorState| {
            let k = kinds(s, |k| matches!(k, ObjectKind::Opening { .. }))[0];
            loma_core::query::opening_span(s.doc(), k).unwrap()
        };
        let (ends, before) = (wall_ends(&s), door(&s));
        let at = Point::new(2000., 0.);
        for up in [290., 1000.] {
            drag(&mut s, at, Point::new(2000., -up), ALT);
            assert_eq!(
                wall_ends(&s),
                [
                    ((0., -up), (5000., -up)),
                    ((5000., -up), (5000., 4000.)),
                    ((5000., 4000.), (0., 4000.)),
                    ((0., 4000.), (0., -up)),
                ]
            );
            let after = door(&s);
            assert!(
                after.a.distance(before.a) < 1e-6,
                "the neighbour's door stays put"
            );
            let room = kinds(&s, |k| matches!(k, ObjectKind::Room { .. }))[0].clone();
            let area = crate::house::room_space(&room).unwrap().area();
            assert!(
                (area / 1e6 - 4.7 * (3.7 + up / 1000.)).abs() < 0.01,
                "{area}"
            );
            assert!(s.undo(3), "one step");
            assert_eq!(wall_ends(&s), ends);
            assert!(door(&s).a.distance(before.a) < 1e-6);
        }
    }

    #[test]
    fn moving_one_wall_leaves_locked_neighbours() {
        let mut s = house_state(outer());
        let mut n = s.doc().objects[1].clone();
        n.locked = true;
        s.replace_object(n, 1).unwrap();
        drag(
            &mut s,
            Point::new(2000., 0.),
            Point::new(2000., -1000.),
            ALT,
        );
        assert_eq!(wall_ends(&s)[1], ((5000., 0.), (5000., 4000.)));
        assert_eq!(wall_ends(&s)[3], ((0., 4000.), (0., -1000.)));
    }

    #[test]
    fn several_walls_are_edited_together_in_one_step() {
        let mut s = house_state(outer());
        s.selection = s.doc().objects.iter().map(|o| o.id).collect();
        assert_eq!(
            s.shared_wall_value(crate::inspector::Field::Thickness)
                .as_deref(),
            Some("30 cm")
        );
        s.edit_walls(crate::inspector::Field::Thickness, "25 cm", 2)
            .unwrap();
        let thick = |s: &crate::state::EditorState| -> Vec<f64> {
            kinds(s, |_| true)
                .iter()
                .map(|k| match k {
                    ObjectKind::Wall { thickness, .. } => *thickness,
                    _ => 0.,
                })
                .collect()
        };
        assert_eq!(thick(&s), [250.; 4]);
        assert!(
            s.edit_walls(crate::inspector::Field::Thickness, "wide", 2)
                .is_err()
        );
        s.lock_walls(true, 3);
        assert!(s.doc().objects.iter().all(|o| o.locked));
        assert!(s.undo(4) && s.undo(4));
        assert_eq!(thick(&s), [300.; 4]);
        // different values show as none; anything but walls has no shared fields
        s.selection.truncate(2);
        s.edit_walls(crate::inspector::Field::Thickness, "10 cm", 5)
            .unwrap();
        s.selection = s.doc().objects.iter().map(|o| o.id).collect();
        assert_eq!(
            s.shared_wall_value(crate::inspector::Field::Thickness)
                .as_deref(),
            Some("")
        );
        s.set_tool(house_tool(HouseTool::FillRoom));
        click(&mut s, Point::new(2500., 2000.), NO);
        s.selection = s.doc().objects.iter().map(|o| o.id).collect();
        assert_eq!(
            s.shared_wall_value(crate::inspector::Field::Thickness),
            None
        );
    }

    #[test]
    fn deleting_a_run_takes_its_doors_and_undo_brings_them_back() {
        let mut s = house_state(outer());
        s.set_tool(house_tool(HouseTool::Door));
        click(&mut s, Point::new(2500., 4000.), NO);
        assert_eq!(s.doc().objects.len(), 5);
        s.set_tool(ToolKind::Select);
        s.selection.clear();
        s.handle(Input::DoubleClick(Point::new(0., 2000.), NO), 1);
        s.handle(Input::Key(Key::Delete, NO), 2);
        assert!(s.doc().objects.is_empty());
        assert!(s.undo(3));
        assert_eq!(s.doc().objects.len(), 5);
    }

    #[test]
    fn dragging_a_corner_remitres_it_and_refills_the_room_in_one_step() {
        let mut s = house_state(outer());
        s.set_tool(house_tool(HouseTool::Door));
        click(&mut s, Point::new(5000., 2000.), NO); // on the wall that follows
        s.set_tool(house_tool(HouseTool::FillRoom));
        click(&mut s, Point::new(2500., 2000.), NO);
        let area = |s: &crate::state::EditorState| -> f64 {
            kinds(s, |k| matches!(k, ObjectKind::Room { .. }))
                .iter()
                .map(|k| crate::house::room_space(k).unwrap().area())
                .sum()
        };
        let all = |s: &crate::state::EditorState| -> Vec<ObjectKind> {
            s.doc().objects.iter().map(|o| o.kind.clone()).collect()
        };
        let before = (all(&s), area(&s));
        let first = s
            .doc()
            .objects
            .iter()
            .find(|o| matches!(o.kind, ObjectKind::Wall { .. }))
            .unwrap()
            .id;
        s.set_tool(ToolKind::Select);
        s.selection = vec![first];
        drag(&mut s, Point::new(5000., 0.), Point::new(6000., 0.), ALT);
        let walls = loma_core::query::house_outlines(s.doc());
        // both walls at the corner share its two joint points
        let near: Vec<_> = walls
            .values()
            .filter(|w| {
                w.start.distance(Point::new(6000., 0.)) < 1.
                    || w.end.distance(Point::new(6000., 0.)) < 1.
            })
            .collect();
        assert_eq!(near.len(), 2);
        let shared = near[0]
            .polygon()
            .into_iter()
            .filter(|p| near[1].polygon().iter().any(|q| p.distance(*q) < 1e-6))
            .count();
        assert_eq!(shared, 2);
        assert_eq!(kinds(&s, |k| matches!(k, ObjectKind::Room { .. })).len(), 1);
        assert!(area(&s) > before.1 * 1.05, "the room grew with its corner");
        let room = s
            .doc()
            .objects
            .iter()
            .find(|o| matches!(o.kind, ObjectKind::Room { .. }));
        assert_eq!(room.unwrap().revision, 2, "filled again just once");
        assert_eq!(
            kinds(&s, |k| matches!(k, ObjectKind::Opening { .. })).len(),
            1
        );
        assert!(s.undo(3));
        assert_eq!(all(&s), before.0, "one step back");
    }

    #[test]
    fn duplicating_a_run_keeps_each_door_on_its_own_copy() {
        let mut s = house_state(outer());
        s.set_tool(house_tool(HouseTool::Door));
        click(&mut s, Point::new(2500., 4000.), NO);
        s.set_tool(ToolKind::Select);
        let old: Vec<_> = s.doc().objects.iter().map(|o| o.id).collect();
        s.selection = old.clone();
        s.duplicate_selection(2);
        assert_eq!(s.doc().objects.len(), 10);
        let on: Vec<_> = kinds(&s, |k| matches!(k, ObjectKind::Opening { .. }))
            .into_iter()
            .map(|k| match k {
                ObjectKind::Opening { on, .. } => *on,
                _ => unreachable!(),
            })
            .collect();
        assert!(old.contains(&on[0].wall) && !old.contains(&on[1].wall));
        assert_eq!(on[0].at, on[1].at);
        let y = |w| loma_core::query::wall_frame(s.doc(), w).unwrap().start.y;
        assert_eq!(y(on[1].wall), y(on[0].wall), "the same side of the copy");
    }

    /// The house with a 100 wall from `a` to `b`.
    fn with_inner(a: (f64, f64), b: (f64, f64)) -> crate::state::EditorState {
        let mut k = outer();
        k.push(wall(a, b, 100.));
        house_state(k)
    }

    fn near(a: (f64, f64), b: (f64, f64)) -> bool {
        (a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01
    }

    #[test]
    fn an_inner_wall_follows_the_outer_wall() {
        // one end on the centreline, one at the face
        let mut s = with_inner((2500., 0.), (2500., 3850.));
        s.set_tool(house_tool(HouseTool::Door));
        click(&mut s, Point::new(2500., 2000.), NO);
        s.set_tool(house_tool(HouseTool::FillRoom));
        click(&mut s, Point::new(1000., 2000.), NO);
        click(&mut s, Point::new(4000., 2000.), NO);
        s.set_tool(ToolKind::Select);
        s.selection.clear();
        let door = |s: &crate::state::EditorState| {
            let k = kinds(s, |k| matches!(k, ObjectKind::Opening { .. }))[0];
            loma_core::query::opening_span(s.doc(), k).unwrap().a
        };
        let was = door(&s);
        for (from, to, ends) in [
            // up, and down: longer and shorter
            (
                (1000., 0.),
                (1000., -1000.),
                ((2500., -1000.), (2500., 3850.)),
            ),
            (
                (1000., 0.),
                (1000., 1000.),
                ((2500., 1000.), (2500., 3850.)),
            ),
            // the end at a face stays at the face
            (
                (1000., 4000.),
                (1000., 5000.),
                ((2500., 0.), (2500., 4850.)),
            ),
        ] {
            drag(
                &mut s,
                Point::new(from.0, from.1),
                Point::new(to.0, to.1),
                ALT,
            );
            let got = wall_ends(&s)[4];
            assert!(near(got.0, ends.0) && near(got.1, ends.1), "{got:?}");
            assert!(door(&s).distance(was) < 0.01, "the door stays put");
            let grown = 3700. + (to.1 - from.1) * if from.1 == 0. { -1. } else { 1. };
            for k in kinds(&s, |k| matches!(k, ObjectKind::Room { .. })) {
                let a = crate::house::room_space(k).unwrap().area();
                assert!((a - 2300. * grown).abs() < 100., "{a}");
            }
            assert!(s.undo(3), "one step");
            assert_eq!(wall_ends(&s)[4], ((2500., 0.), (2500., 3850.)));
            s.selection.clear();
        }
    }

    #[test]
    fn a_door_that_no_longer_fits_goes_whichever_way_its_wall_was_drawn() {
        let (top, bottom) = ((2500., 0.), (2500., 4000.));
        for (a, b) in [(top, bottom), (bottom, top)] {
            let mut s = with_inner(a, b);
            s.set_tool(house_tool(HouseTool::Door));
            click(&mut s, Point::new(2500., 1500.), NO);
            s.set_tool(ToolKind::Select);
            s.selection.clear();
            drag(&mut s, Point::new(1000., 0.), Point::new(1000., 3300.), ALT);
            let inner = wall_ends(&s)[4];
            assert_eq!((inner.0.1 - inner.1.1).abs(), 700., "{inner:?}");
            assert!(kinds(&s, |k| matches!(k, ObjectKind::Opening { .. })).is_empty());
            assert_eq!(s.notice(), Some(crate::strings::EN.opening_gone));
            assert!(s.undo(3), "one step");
            assert_eq!(
                kinds(&s, |k| matches!(k, ObjectKind::Opening { .. })).len(),
                1
            );
            // deleting a wall with its door needs no message
            s.selection = vec![s.doc().objects[4].id];
            s.delete_selection(4);
            assert_ne!(s.notice(), Some(crate::strings::EN.opening_gone));
        }
    }

    #[test]
    fn a_slanted_inner_wall_keeps_its_direction() {
        let mut s = with_inner((2000., 0.), (3000., 4000.));
        drag(
            &mut s,
            Point::new(1000., 0.),
            Point::new(1000., -1000.),
            ALT,
        );
        let got = wall_ends(&s)[4];
        assert!(
            near(got.0, (1750., -1000.)) && near(got.1, (3000., 4000.)),
            "{got:?}"
        );
    }

    #[test]
    fn an_inner_wall_stays_when_it_cant_follow() {
        // it would be left with under 10 cm
        let mut s = with_inner((2500., 0.), (2500., 1000.));
        drag(&mut s, Point::new(1000., 0.), Point::new(1000., 950.), ALT);
        assert_eq!(wall_ends(&s)[4], ((2500., 0.), (2500., 1000.)));
        // its line misses the wall's new place
        let mut s = house_state(vec![
            wall((0., 0.), (5000., 0.), 300.),
            wall((4500., 0.), (4500., 3000.), 100.),
        ]);
        s.selection = vec![s.doc().objects[0].id];
        drag(
            &mut s,
            Point::new(1000., 0.),
            Point::new(-1000., -500.),
            ALT,
        );
        assert_eq!(wall_ends(&s)[1], ((4500., 0.), (4500., 3000.)));
        // the wall turned nearly along it
        let mut s = house_state(vec![
            wall((0., 0.), (5000., 0.), 300.),
            wall((200., 0.), (200., 3000.), 100.),
        ]);
        s.selection = vec![s.doc().objects[0].id];
        drag(&mut s, Point::new(5000., 0.), Point::new(400., 5000.), ALT);
        assert_eq!(wall_ends(&s)[0], ((0., 0.), (400., 5000.)));
        assert_eq!(wall_ends(&s)[1], ((200., 0.), (200., 3000.)));
    }

    #[test]
    fn a_locked_inner_wall_stays() {
        let mut s = with_inner((2500., 0.), (2500., 4000.));
        let mut n = s.doc().objects[4].clone();
        n.locked = true;
        s.replace_object(n, 1).unwrap();
        drag(
            &mut s,
            Point::new(1000., 0.),
            Point::new(1000., -1000.),
            ALT,
        );
        assert_eq!(wall_ends(&s)[4], ((2500., 0.), (2500., 4000.)));
    }

    #[test]
    fn walls_meeting_on_a_moved_wall_stay_together() {
        // two slanted walls ending in one spot on the top wall
        let mut k = outer();
        k.push(wall((2500., 0.), (1500., 4000.), 100.));
        k.push(wall((2500., 0.), (3500., 4000.), 100.));
        let mut s = house_state(k);
        drag(
            &mut s,
            Point::new(1000., 0.),
            Point::new(1000., -1000.),
            ALT,
        );
        let e = wall_ends(&s);
        assert!(
            near(e[4].0, e[5].0) && (e[4].0.1 + 1000.).abs() < 0.01,
            "{e:?}"
        );
    }

    #[test]
    fn the_preview_shows_what_the_drop_gives() {
        let mut s = with_inner((2500., 0.), (2500., 4000.));
        let (from, to) = (Point::new(1000., 0.), Point::new(1000., -1000.));
        s.handle(Input::Down(from, ALT), 1);
        s.handle(Input::Move(from.midpoint(to), ALT), 1);
        s.handle(Input::Move(to, ALT), 1);
        let shown = s.preview.shapes.clone();
        s.handle(Input::Up(to, ALT), 1);
        let inner = crate::render::outline(
            &s.doc()
                .objects
                .iter()
                .rfind(|o| matches!(o.kind, ObjectKind::Wall { .. }))
                .unwrap()
                .kind,
        );
        assert!(shown.contains(&inner), "{shown:?} lacks {inner:?}");
    }
}
