//! Rooms made from walls: they appear when walls close off a space, and stay
//! themselves when walls move, split them or join them.

use std::collections::HashMap;

use kurbo::Vec2;
use loma_core::command::Command;
use loma_core::geometry::{Point, Space};
use loma_core::model::{Document, FloorFinish, LayerId, Object, ObjectId, ObjectKind, StoreyId};
use loma_core::query::{floor_view, house_spaces};

use crate::house::{default_room_height, room_space, same_walls, space_shapes, wall_distance};
use crate::strings::EN;

/// A newly closed space becomes a room by itself from this size (mm²).
const ROOM_SIZE: f64 = 1_000_000.0;
/// Areas this close (mm²) are the same.
const SAME_AREA: f64 = 100.0;

/// What a change of walls does to the rooms.
#[derive(Default)]
pub struct RoomChanges {
    pub commands: Vec<Command>,
    /// Two rooms became one.
    pub merged: bool,
}

/// The space at `p`; None if it's in a wall or not closed off.
pub fn space_at(doc: &Document, p: Point) -> Option<Space> {
    house_spaces(doc).into_iter().find(|s| s.contains(p))
}

/// The room covering at least half of `space`.
pub fn room_in(doc: &Document, space: &Space) -> Option<ObjectId> {
    doc.objects
        .iter()
        .find(|o| room_space(&o.kind).is_some_and(|r| covers(&r, space)))
        .map(|o| o.id)
}

fn covers(floor: &Space, space: &Space) -> bool {
    floor.overlap(space) >= space.area() / 2.0
}

fn same(a: &Space, b: &Space) -> bool {
    (a.area() - b.area()).abs() <= SAME_AREA && a.overlap(b) >= a.area() - SAME_AREA
}

fn shifted(s: &Space, d: Vec2) -> Space {
    let ring = |r: &Vec<Point>| r.iter().map(|p| *p + d).collect();
    Space {
        outer: ring(&s.outer),
        holes: s.holes.iter().map(ring).collect(),
    }
}

/// A room that follows its walls: where its floor was, and the spaces now
/// sharing it, most first.
struct Follower<'a> {
    room: &'a Object,
    /// Locked, or on a locked or hidden layer: never deleted.
    kept: bool,
    floor: Space,
    wants: Vec<(usize, f64)>,
    /// Its floor is now in other spaces, so without one it's gone.
    lost: bool,
}

/// How far each wall that moved without turning or stretching went, once each.
fn wall_steps(before: &Document, after: &Document) -> Vec<Vec2> {
    let ends = |d: &Document| -> HashMap<ObjectId, (Point, Point)> {
        d.objects
            .iter()
            .filter_map(|o| match o.kind {
                ObjectKind::Wall { start, end, .. } => Some((o.id, (start, end))),
                _ => None,
            })
            .collect()
    };
    let was = ends(before);
    let mut steps: Vec<Vec2> = Vec::new();
    for (id, now) in ends(after) {
        let Some(old) = was.get(&id) else { continue };
        let d = now.0 - old.0;
        let whole = (now.1 - old.1 - d).hypot() < 0.01;
        if whole && d.hypot() > 0.01 && steps.iter().all(|s| (*s - d).hypot() > 0.01) {
            steps.push(d);
        }
    }
    steps.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    steps
}

/// The spaces `floor` could go on being, most shared first: those that hold
/// half of it, or that it holds half of. A sliver of floor is no claim.
fn wanted(now: &[Space], floor: &Space) -> Vec<(usize, f64)> {
    let mut out = shared(now, floor);
    let least = |i: usize| now[i].area().min(floor.area()) / 2.0;
    let real = out.iter().filter(|w| w.1 >= least(w.0)).count();
    if real > 0 {
        out.retain(|w| w.1 >= least(w.0));
    } else if covered(&out, floor) {
        out.truncate(1);
    } else {
        out.clear();
    }
    out
}

/// True when at least half of `floor` is in the spaces sharing it.
fn covered(shared: &[(usize, f64)], floor: &Space) -> bool {
    shared.iter().map(|w| w.1).sum::<f64>() >= floor.area() / 2.0
}

/// The spaces sharing floor with `floor`, most first.
fn shared(now: &[Space], floor: &Space) -> Vec<(usize, f64)> {
    let mut out: Vec<(usize, f64)> = now
        .iter()
        .map(|s| s.overlap(floor))
        .enumerate()
        .filter(|(_, shared)| *shared > SAME_AREA)
        .collect();
    out.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    out
}

/// Give each claimant one of the spaces it wants (best first), moving earlier
/// ones to another they want where that makes room. Earlier claimants never
/// lose out. `taken[space]` is who has it.
fn give(who: usize, wants: &[Vec<usize>], taken: &mut [Option<usize>], tried: &mut [bool]) -> bool {
    for &space in &wants[who] {
        if std::mem::replace(&mut tried[space], true) {
            continue;
        }
        if taken[space].is_none_or(|other| give(other, wants, taken, tried)) {
            taken[space] = Some(who);
            return true;
        }
    }
    false
}

/// `follow` on every floor there was or is.
pub fn follow_all(before: &Document, after: &Document) -> RoomChanges {
    let mut floors = vec![None];
    for s in before.storeys.iter().chain(&after.storeys) {
        if !floors.contains(&Some(s.id)) {
            floors.push(Some(s.id));
        }
    }
    let mut out = RoomChanges::default();
    for floor in floors {
        let changes = follow(before, after, floor);
        out.commands.extend(changes.commands);
        out.merged |= changes.merged;
    }
    out
}

/// What the rooms do when walls change from `before` to `after`: each room
/// keeps a space its floor was in, the larger part of a split keeps the room,
/// a room left without a space is gone, and a newly closed space becomes a
/// room. Hand-drawn rooms are left alone. Only rooms and walls on `floor`
/// count.
pub fn follow(before: &Document, after: &Document, floor: Option<StoreyId>) -> RoomChanges {
    // new rooms go under every wall, whichever floor it is on
    let index = (after.objects.iter())
        .position(|o| o.kind.is_house() && !matches!(o.kind, ObjectKind::Room { .. }))
        .unwrap_or(after.objects.len());
    let (before, after) = (&*floor_view(before, floor), &*floor_view(after, floor));
    if same_walls(before, after) {
        return RoomChanges::default();
    }
    let (was, now) = (house_spaces(before), house_spaces(after));
    let steps = wall_steps(before, after);
    // a space whose walls all moved together went with them
    let went: Vec<Vec2> = was
        .iter()
        .map(|s| {
            let stayed = now.iter().any(|n| same(s, n));
            steps
                .iter()
                .find(|d| !stayed && now.iter().any(|n| same(&shifted(s, **d), n)))
                .copied()
                .unwrap_or(Vec2::ZERO)
        })
        .collect();

    let kept = |o: &Object| {
        let layer = after.layer(o.layer);
        o.locked || !layer.is_some_and(|l| l.visible && !l.locked)
    };
    // where each room that follows its walls had its floor
    let mut floors: Vec<Follower> = after
        .objects
        .iter()
        .filter(|o| matches!(o.kind, ObjectKind::Room { seed: Some(_), .. }))
        .filter_map(|o| {
            let floor = room_space(&o.kind)?;
            let unmoved = before.object(o.id).is_some_and(|b| b.kind == o.kind);
            let home = shared(&was, &floor).first().copied().filter(|_| unmoved);
            let floor = shifted(&floor, home.map_or(Vec2::ZERO, |(i, _)| went[i]));
            let wants = wanted(&now, &floor);
            let lost = covered(&shared(&now, &floor), &floor);
            Some(Follower {
                room: o,
                kept: kept(o),
                floor,
                wants,
                lost,
            })
        })
        .collect();
    // rooms to be kept choose first, then those with most floor to keep
    floors.sort_by(|a, b| {
        let most = |f: &Follower| f.wants.first().map_or(0.0, |w| w.1);
        (b.kept.cmp(&a.kept))
            .then(most(b).total_cmp(&most(a)))
            .then(a.room.id.cmp(&b.room.id))
    });
    // spaces left empty before stay so: they choose last
    let moved: Vec<Space> = was.iter().zip(&went).map(|(s, d)| shifted(s, *d)).collect();
    let empty = (was.iter().zip(&moved))
        .filter(|(old, _)| room_in(before, old).is_none())
        .map(|(_, new)| wanted(&now, new));
    let wants: Vec<Vec<usize>> = (floors.iter().map(|f| f.wants.clone()))
        .chain(empty)
        .map(|w| w.into_iter().map(|(space, _)| space).collect())
        .collect();
    let mut taken = vec![None; now.len()];
    let given: Vec<bool> = (0..wants.len())
        .map(|who| give(who, &wants, &mut taken, &mut vec![false; now.len()]))
        .collect();

    let mut out = RoomChanges::default();
    for (i, space) in now.iter().enumerate() {
        if let Some(who) = taken[i] {
            // an empty space's own claim leaves it empty
            let room = floors.get(who);
            out.commands
                .extend(room.and_then(|f| refilled(f.room, space)));
            continue;
        }
        let by_hand = after.objects.iter().any(|o| {
            matches!(o.kind, ObjectKind::Room { seed: None, .. })
                && room_space(&o.kind).is_some_and(|r| covers(&r, space))
        });
        if by_hand {
            continue;
        }
        let object = if let Some(from) = floors.iter().find(|f| covers(&f.floor, space)) {
            Some(part_of(from.room, space))
        } else {
            let closed: f64 = moved.iter().map(|s| s.overlap(space)).sum();
            (space.area() >= ROOM_SIZE && closed < space.area() / 2.0)
                .then(|| new_room(after, floor, space))
                .flatten()
        };
        out.commands
            .extend(object.map(|object| Command::Insert { object, index }));
    }
    // rooms whose space went to another; one that is only open stays as it is
    for (f, given) in floors.iter().zip(given) {
        if !given && f.lost && !f.kept {
            out.commands.push(Command::Delete { id: f.room.id });
            out.merged = true;
        }
    }
    out
}

/// `room` made to fill `space`; None if it does already.
fn refilled(room: &Object, space: &Space) -> Option<Command> {
    if room_space(&room.kind).is_some_and(|r| same(&r, space)) {
        return None;
    }
    let mut object = room.clone();
    if let ObjectKind::Room {
        shape, holes, seed, ..
    } = &mut object.kind
    {
        (*shape, *holes) = space_shapes(space);
        if !seed.is_some_and(|p| space.contains(p)) {
            *seed = Some(space.inside_point());
        }
    }
    Some(Command::Replace { object })
}

/// A new room in a part cut off from `from`, with its floor and height.
fn part_of(from: &Object, space: &Space) -> Object {
    let mut kind = from.kind.clone();
    if let ObjectKind::Room {
        shape, holes, seed, ..
    } = &mut kind
    {
        (*shape, *holes) = space_shapes(space);
        *seed = Some(space.inside_point());
    }
    let mut o = Object::new(EN.kind_room, kind, from.layer);
    o.style = from.style.clone();
    o.storey = from.storey;
    o
}

/// A new room in a newly closed space, on the layer of the wall beside it.
fn new_room(doc: &Document, floor: Option<StoreyId>, space: &Space) -> Option<Object> {
    let edge = space.outer[0].midpoint(space.outer[1]);
    let layer = wall_beside(doc, edge)?;
    let mut o = Object::new(EN.kind_room, room_kind(doc, floor, space, None), layer);
    o.storey = floor;
    Some(o)
}

/// A wooden floor filling `space` on `floor` (whose view `doc` is), clicked at
/// `seed` if it was clicked.
pub(crate) fn room_kind(
    doc: &Document,
    floor: Option<StoreyId>,
    space: &Space,
    seed: Option<Point>,
) -> ObjectKind {
    let (shape, holes) = space_shapes(space);
    ObjectKind::Room {
        height: default_room_height(doc, floor, &shape),
        shape,
        holes,
        floor: FloorFinish::Wood,
        seed: Some(seed.unwrap_or_else(|| space.inside_point())),
    }
}

fn wall_beside(doc: &Document, p: Point) -> Option<LayerId> {
    doc.objects
        .iter()
        .filter_map(|o| Some((wall_distance(&o.kind, p)?, o.layer)))
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, layer)| layer)
}

#[cfg(test)]
mod tests {

    use loma_core::geometry::{Point, Shape};
    use loma_core::model::{Color, FloorFinish, Object, ObjectId, ObjectKind};

    use crate::catalog::{HouseTool, house_tool};
    use crate::house::room_space;
    use crate::inspector::room_open;
    use crate::state::EditorState;
    use crate::strings::EN;
    use crate::test_util::{NO, click, state_with};
    use crate::tools::{Input, Key, Modifiers, ToolKind};

    const ALT: Modifiers = Modifiers {
        shift: false,
        alt: true,
        ctrl: false,
    };

    fn empty() -> EditorState {
        let mut s = state_with(vec![]);
        s.set_part(crate::part::Part::House);
        s
    }

    fn p(x: f64, y: f64) -> Point {
        Point::new(x, y)
    }

    fn draw(s: &mut EditorState, tool: HouseTool, points: &[(f64, f64)]) {
        s.set_tool(house_tool(tool));
        for q in points {
            s.handle(Input::Down(p(q.0, q.1), ALT), 1);
            s.handle(Input::Up(p(q.0, q.1), ALT), 1);
        }
        s.handle(Input::Key(Key::Enter, NO), 1);
        s.set_tool(ToolKind::Select);
    }

    /// Outer walls, 300 thick, from (0, 0) to (w, h).
    fn boxed(s: &mut EditorState, w: f64, h: f64) {
        draw(
            s,
            HouseTool::ExteriorWall,
            &[(0., 0.), (w, 0.), (w, h), (0., h), (0., 0.)],
        );
    }

    /// The 5 × 4 m house: one room.
    fn house() -> EditorState {
        let mut s = empty();
        boxed(&mut s, 5000., 4000.);
        s
    }

    /// The house with a 100 wall at x: two rooms.
    fn divided(x: f64) -> EditorState {
        let mut s = house();
        draw(&mut s, HouseTool::InteriorWall, &[(x, 0.), (x, 4000.)]);
        s
    }

    fn drag(s: &mut EditorState, from: Point, to: Point) {
        s.set_tool(ToolKind::Select);
        s.handle(Input::Down(from, ALT), 1);
        s.handle(Input::Move(from.midpoint(to), ALT), 1);
        s.handle(Input::Move(to, ALT), 1);
        s.handle(Input::Up(to, ALT), 1);
    }

    fn rooms(s: &EditorState) -> Vec<&Object> {
        let is = |o: &&Object| matches!(o.kind, ObjectKind::Room { .. });
        s.doc().objects.iter().filter(is).collect()
    }

    fn area(o: &Object) -> f64 {
        room_space(&o.kind).unwrap().area()
    }

    /// Name and area in m² (to 0.01) of every room, by name.
    fn list(s: &EditorState) -> Vec<(String, f64)> {
        let mut l: Vec<_> = rooms(s)
            .iter()
            .map(|o| (o.name.clone(), (area(o) / 1e4).round() / 100.))
            .collect();
        l.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        l
    }

    fn is_list(s: &EditorState, want: &[(&str, f64)]) {
        let want: Vec<_> = want
            .iter()
            .map(|w| (w.0.to_string(), (w.1 * 100.).round() / 100.))
            .collect();
        assert_eq!(list(s), want);
    }

    /// The room holding `at`.
    fn room_at(s: &EditorState, at: Point) -> Object {
        let holds = |o: &&&Object| room_space(&o.kind).unwrap().contains(at);
        (*rooms(s).iter().find(holds).expect("a room there")).clone()
    }

    fn change(s: &mut EditorState, at: Point, f: impl Fn(&mut Object)) -> ObjectId {
        let mut o = room_at(s, at);
        f(&mut o);
        let id = o.id;
        s.replace_object(o, 1).unwrap();
        id
    }

    fn name(s: &mut EditorState, at: Point, n: &str) -> ObjectId {
        change(s, at, |o| o.name = n.into())
    }

    /// Undo gives `before` back in one step, and redo the present again.
    fn one_step(s: &mut EditorState, before: &[ObjectKind]) {
        let kinds = |s: &EditorState| -> Vec<ObjectKind> {
            s.doc().objects.iter().map(|o| o.kind.clone()).collect()
        };
        let now = kinds(s);
        assert!(s.undo(2));
        assert_eq!(kinds(s), before);
        assert!(s.redo(3));
        assert_eq!(kinds(s), now);
    }

    fn kinds(s: &EditorState) -> Vec<ObjectKind> {
        s.doc().objects.iter().map(|o| o.kind.clone()).collect()
    }

    #[test]
    fn closing_the_walls_makes_the_room() {
        let mut s = house();
        is_list(&s, &[("Room", 4.7 * 3.7)]);
        assert!((area(rooms(&s)[0]) - 4700. * 3700.).abs() <= 100.);
        assert!(
            matches!(s.doc().objects[0].kind, ObjectKind::Room { .. }),
            "under the walls"
        );
        assert_eq!(s.selection.len(), 4, "the walls stay selected");
        assert!(!s.selection.contains(&rooms(&s)[0].id));
        assert!(!room_open(s.doc(), rooms(&s)[0]));
        one_step(&mut s, &[]);
    }

    #[test]
    fn a_small_space_isnt_filled_by_itself() {
        let mut s = empty();
        boxed(&mut s, 1200., 1200.);
        is_list(&s, &[]);
        s.set_tool(house_tool(HouseTool::FillRoom));
        click(&mut s, p(600., 600.), NO);
        is_list(&s, &[("Room", 0.81)]);
    }

    #[test]
    fn a_deleted_room_stays_deleted_when_a_wall_moves() {
        let mut s = house();
        s.selection = vec![rooms(&s)[0].id];
        s.delete_selection(1);
        for to in [p(2000., -500.), p(2000., 700.)] {
            drag(&mut s, p(2000., 0.), to);
            is_list(&s, &[]);
            assert!(s.undo(2));
        }
        // the whole house moved: still empty
        s.selection = s.doc().objects.iter().map(|o| o.id).collect();
        drag(&mut s, p(2000., 0.), p(12_000., 9000.));
        is_list(&s, &[]);
    }

    #[test]
    fn an_empty_space_stays_empty_when_it_takes_over_a_room() {
        let mut s = divided(1500.);
        name(&mut s, p(4000., 2000.), "Kitchen");
        s.selection = vec![room_at(&s, p(700., 2000.)).id];
        s.delete_selection(1);
        drag(&mut s, p(1500., 1000.), p(4000., 1000.));
        is_list(&s, &[("Kitchen", 0.8 * 3.7)]);
    }

    #[test]
    fn moving_walls_keeps_name_floor_height_and_colour() {
        let mut s = divided(2500.);
        let red = Color(200, 10, 10, 255);
        let id = change(&mut s, p(1000., 1000.), |o| {
            o.name = "Kitchen".into();
            o.style.fill = Some(red);
            if let ObjectKind::Room { floor, height, .. } = &mut o.kind {
                (*floor, *height) = (FloorFinish::Tile, 2700.);
            }
        });
        let before = kinds(&s);
        drag(&mut s, p(2500., 1000.), p(3500., 1000.));
        is_list(&s, &[("Kitchen", 3.3 * 3.7), ("Room", 1.3 * 3.7)]);
        let o = s.doc().object(id).unwrap();
        assert_eq!(o.style.fill, Some(red));
        assert!(matches!(
            o.kind,
            ObjectKind::Room { floor: FloorFinish::Tile, height, .. } if height == 2700.
        ));
        one_step(&mut s, &before);
    }

    #[test]
    fn a_moved_run_of_walls_takes_its_rooms_along() {
        let mut s = divided(2500.);
        name(&mut s, p(1000., 1000.), "Kitchen");
        // the walls only, and far enough to leave the old place
        s.selection = s
            .doc()
            .objects
            .iter()
            .filter(|o| matches!(o.kind, ObjectKind::Wall { .. }))
            .map(|o| o.id)
            .collect();
        drag(&mut s, p(1000., 0.), p(21_000., 0.));
        is_list(&s, &[("Kitchen", 2.3 * 3.7), ("Room", 2.3 * 3.7)]);
        assert_eq!(room_at(&s, p(21_000., 1000.)).name, "Kitchen");
        assert!(rooms(&s).iter().all(|o| !room_open(s.doc(), o)));
    }

    #[test]
    fn the_larger_part_keeps_the_room() {
        let mut s = house();
        change(&mut s, p(500., 2000.), |o| {
            o.name = "Kitchen".into();
            if let ObjectKind::Room { floor, seed, .. } = &mut o.kind {
                *floor = FloorFinish::Tile;
                *seed = Some(p(500., 2000.));
            }
        });
        let before = kinds(&s);
        draw(
            &mut s,
            HouseTool::InteriorWall,
            &[(1500., 0.), (1500., 4000.)],
        );
        is_list(&s, &[("Kitchen", 3.3 * 3.7), ("Room", 1.3 * 3.7)]);
        for o in rooms(&s) {
            assert!(!room_open(s.doc(), o));
            assert!(matches!(
                &o.kind,
                ObjectKind::Room { floor: FloorFinish::Tile, seed: Some(q), .. }
                    if room_space(&o.kind).unwrap().contains(*q)
            ));
        }
        one_step(&mut s, &before);
    }

    #[test]
    fn taking_out_a_wall_joins_two_rooms() {
        let mut s = divided(1500.);
        name(&mut s, p(4000., 2000.), "Kitchen");
        name(&mut s, p(700., 2000.), "Larder");
        let before = kinds(&s);
        click(&mut s, p(1500., 1000.), NO);
        s.handle(Input::Key(Key::Delete, NO), 1);
        is_list(&s, &[("Kitchen", 4.7 * 3.7)]);
        assert_eq!(s.notice(), Some(EN.rooms_merged));
        one_step(&mut s, &before);
        assert!(s.undo(2));
        is_list(&s, &[("Kitchen", 3.3 * 3.7), ("Larder", 1.3 * 3.7)]);
    }

    #[test]
    fn a_locked_room_wins_a_merge() {
        let mut s = divided(1500.);
        name(&mut s, p(4000., 2000.), "Kitchen");
        change(&mut s, p(700., 2000.), |o| {
            o.name = "Larder".into();
            o.locked = true;
        });
        click(&mut s, p(1500., 1000.), NO);
        s.handle(Input::Key(Key::Delete, NO), 1);
        is_list(&s, &[("Larder", 4.7 * 3.7)]);
    }

    #[test]
    fn an_opened_room_keeps_its_outline_and_closes_again() {
        let mut s = house();
        let id = name(&mut s, p(1000., 1000.), "Kitchen");
        let was = s.doc().object(id).unwrap().kind.clone();
        s.selection.clear();
        click(&mut s, p(2000., 0.), NO);
        s.handle(Input::Key(Key::Delete, NO), 1);
        assert_eq!(s.notice(), None);
        assert_eq!(s.doc().object(id).unwrap().kind, was);
        assert!(room_open(s.doc(), s.doc().object(id).unwrap()));
        draw(&mut s, HouseTool::ExteriorWall, &[(0., 0.), (5000., 0.)]);
        is_list(&s, &[("Kitchen", 4.7 * 3.7)]);
        assert!(!room_open(s.doc(), s.doc().object(id).unwrap()));
    }

    #[test]
    fn a_hand_drawn_room_is_left_alone() {
        let by_hand = ObjectKind::Room {
            shape: Shape::rect(p(200., 200.), 4500., 3500.),
            holes: vec![],
            floor: FloorFinish::Stone,
            height: 2500.,
            seed: None,
        };
        let mut s = state_with(vec![by_hand.clone()]);
        s.set_part(crate::part::Part::House);
        boxed(&mut s, 5000., 4000.);
        assert_eq!(rooms(&s).len(), 1);
        drag(&mut s, p(2000., 0.), p(2000., -300.));
        assert_eq!(rooms(&s).len(), 1);
        assert_eq!(rooms(&s)[0].kind, by_hand);
    }

    #[test]
    fn copying_a_house_brings_only_its_own_rooms() {
        let mut s = divided(1500.);
        name(&mut s, p(4000., 2000.), "Kitchen");
        name(&mut s, p(700., 2000.), "Larder");
        s.selection = s.doc().objects.iter().map(|o| o.id).collect();
        s.duplicate_selection(1);
        let twice = [
            ("Kitchen", 3.3 * 3.7),
            ("Kitchen", 3.3 * 3.7),
            ("Larder", 1.3 * 3.7),
            ("Larder", 1.3 * 3.7),
        ];
        is_list(&s, &twice);
        assert_eq!(s.notice(), Some(EN.copy_beside));
        // the copy stands clear, so a wall drawn elsewhere changes nothing
        let (dx, _) = apart(&s);
        assert!(dx >= 5300., "{dx}");
        draw(
            &mut s,
            HouseTool::ExteriorWall,
            &[(30_000., 0.), (30_000., 3000.)],
        );
        is_list(&s, &twice);
        // and still when it is moved
        let copies: Vec<_> = s.doc().objects.iter().map(|o| o.id).collect();
        s.selection = copies[7..14].to_vec();
        drag(&mut s, p(dx + 2500., 0.), p(dx + 2500., 9000.));
        is_list(&s, &twice);
        assert_eq!(s.notice(), None);
        assert_eq!(room_at(&s, p(4000., 2000.)).name, "Kitchen");
        assert_eq!(room_at(&s, p(dx + 4000., 11_000.)).name, "Kitchen");
    }

    /// How far the second Kitchen is from the first.
    fn apart(s: &EditorState) -> (f64, f64) {
        let mut at: Vec<Point> = rooms(s)
            .iter()
            .filter(|o| o.name == "Kitchen")
            .map(|o| room_space(&o.kind).unwrap().inside_point())
            .collect();
        at.sort_by(|a, b| a.x.total_cmp(&b.x));
        (at[1].x - at[0].x, at[1].y - at[0].y)
    }

    #[test]
    fn copying_a_house_twice_keeps_every_copy_clear() {
        let mut s = house();
        for _ in 0..2 {
            s.selection = s.doc().objects[..5].iter().map(|o| o.id).collect();
            s.duplicate_selection(1);
        }
        let floors: Vec<_> = rooms(&s)
            .iter()
            .map(|o| room_space(&o.kind).unwrap())
            .collect();
        assert_eq!(floors.len(), 3);
        for (i, a) in floors.iter().enumerate() {
            assert!(floors[..i].iter().all(|b| a.overlap(b) < 1.));
        }
        // a single wall still lands half a metre off
        let mut s = house();
        let (id, start) = (s.doc().objects.iter())
            .find_map(|o| match o.kind {
                ObjectKind::Wall { start, .. } => Some((o.id, start)),
                _ => None,
            })
            .unwrap();
        s.selection = vec![id];
        s.duplicate_selection(1);
        let copy = s.doc().object(s.selection[0]).unwrap();
        assert!(matches!(copy.kind, ObjectKind::Wall { start: c, .. }
            if (c - start - kurbo::Vec2::new(500., 500.)).hypot() < 1e-6));
    }

    #[test]
    fn an_open_room_stays_when_a_neighbour_moves_into_it() {
        let mut s = divided(2500.);
        name(&mut s, p(1000., 2000.), "Kitchen");
        name(&mut s, p(4000., 2000.), "Bedroom");
        click(&mut s, p(5000., 1000.), NO);
        s.delete_selection(1);
        let bedroom = room_at(&s, p(4000., 2000.));
        drag(&mut s, p(2500., 1000.), p(2700., 1000.));
        assert_eq!(list(&s).len(), 2, "{:?}", list(&s));
        assert_eq!(room_at(&s, p(4000., 2000.)).kind, bedroom.kind);
        assert_eq!(s.notice(), None);
    }

    #[test]
    fn a_room_on_a_locked_or_hidden_layer_is_never_deleted() {
        for hidden in [false, true] {
            let mut s = divided(2500.);
            let bed = name(&mut s, p(4000., 2000.), "Bed");
            let id = loma_core::model::LayerId::new();
            let layer = loma_core::model::Layer {
                id,
                name: "Kept".into(),
                visible: !hidden,
                locked: !hidden,
            };
            s.execute(super::Command::UpsertLayer { layer }, 1);
            let mut o = s.doc().object(bed).unwrap().clone();
            o.layer = id;
            s.replace_object(o, 1).unwrap();
            click(&mut s, p(2500., 1000.), NO);
            s.delete_selection(1);
            assert!(s.doc().object(bed).is_some(), "{hidden}");
        }
    }

    #[test]
    fn a_wall_moved_far_between_two_rooms_keeps_both() {
        let mut s = divided(1500.);
        name(&mut s, p(700., 2000.), "Larder");
        name(&mut s, p(4000., 2000.), "Kitchen");
        // most of the kitchen's floor ends up on the larder's side
        drag(&mut s, p(1500., 1000.), p(4000., 1000.));
        is_list(&s, &[("Kitchen", 0.8 * 3.7), ("Larder", 3.8 * 3.7)]);
        assert_eq!(s.notice(), None);
    }

    #[test]
    fn a_wall_dragged_across_a_room() {
        let mut s = divided(3000.);
        name(&mut s, p(1000., 2000.), "Kitchen");
        name(&mut s, p(4000., 2000.), "Larder");
        let before = kinds(&s);
        drag(&mut s, p(3000., 1000.), p(7000., 1000.));
        is_list(&s, &[("Kitchen", 4.7 * 3.7)]);
        assert_eq!(s.notice(), Some(EN.rooms_merged));
        one_step(&mut s, &before);
    }

    #[test]
    fn filling_a_filled_room_selects_it() {
        let mut s = house();
        let n = s.doc().objects.len();
        s.selection.clear();
        s.set_tool(house_tool(HouseTool::FillRoom));
        click(&mut s, p(1000., 1000.), NO);
        assert_eq!(s.doc().objects.len(), n);
        assert_eq!(s.selection, vec![rooms(&s)[0].id]);
    }

    #[test]
    fn a_free_standing_wall_is_left_out_of_the_floor() {
        let mut s = house();
        draw(
            &mut s,
            HouseTool::ExteriorWall,
            &[(2000., 2000.), (3000., 2000.)],
        );
        is_list(&s, &[("Room", 4.7 * 3.7 - 0.3)]);
    }

    #[test]
    fn older_houses_keep_their_rooms() {
        let text = include_str!("../../loma-core/tests/fixtures/house_v4.loma.json");
        let doc = loma_core::io::from_json(text).unwrap();
        for o in doc
            .objects
            .iter()
            .filter(|o| o.name == "Kitchen" || o.name == "Dining")
        {
            let was = room_space(&o.kind).unwrap().area();
            let ObjectKind::Room { seed: Some(at), .. } = &o.kind else {
                panic!("{o:?}")
            };
            let now = super::space_at(&doc, *at).expect("still closed").area();
            assert!((now - was).abs() < was * 0.005, "{now} {was}");
        }
        let before: Vec<_> = doc.objects.iter().map(|o| (o.id, o.name.clone())).collect();
        let mut s = EditorState::new(doc.clone(), 800., 600.);
        assert_eq!(s.doc(), &doc, "opening changes nothing");
        // the whole left wall, 10 mm in
        let mut left = doc.objects[3].clone();
        if let ObjectKind::Wall { start, end, .. } = &mut left.kind {
            start.x += 10.;
            end.x += 10.;
        }
        s.replace_object(left, 1).unwrap();
        let after: Vec<_> = s
            .doc()
            .objects
            .iter()
            .map(|o| (o.id, o.name.clone()))
            .collect();
        assert_eq!(after, before);
        for o in rooms(&s) {
            assert!(!room_open(s.doc(), o), "{}", o.name);
            let want = if o.name == "Kitchen" {
                FloorFinish::Tile
            } else {
                FloorFinish::Wood
            };
            assert!(matches!(&o.kind, ObjectKind::Room { floor, .. } if *floor == want));
        }
    }

    #[test]
    fn rooms_that_didnt_change_arent_touched() {
        let mut s = divided(2500.);
        let far = room_at(&s, p(4000., 1000.));
        drag(&mut s, p(0., 1000.), p(-500., 1000.));
        assert_eq!(room_at(&s, p(4000., 1000.)).revision, far.revision);
        // nor when only a door is added
        let r = kinds(&s);
        s.set_tool(house_tool(HouseTool::Door));
        click(&mut s, p(2500., 2000.), NO);
        assert_eq!(kinds(&s)[..r.len()], r[..]);
    }

    /// Walls drawn, dragged and deleted anyhow: closed rooms never lie on one
    /// another, and undoing everything gives back the start.
    #[test]
    fn any_edits_keep_rooms_apart() {
        let mut seed = 11u64;
        let mut next = |n: u64| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) % n
        };
        for round in 0..12 {
            let mut s = divided(2500.);
            let start = kinds(&s);
            let mut steps = 0;
            for step in 0..25 {
                let walls: Vec<_> = (s.doc().objects.iter())
                    .filter_map(|o| match o.kind {
                        ObjectKind::Wall { start, end, .. } => Some((o.id, start.midpoint(end))),
                        _ => None,
                    })
                    .collect();
                let mut at = || p((next(13) * 500) as f64, (next(11) * 500) as f64);
                let (a, b) = (at(), at());
                let pick = walls[next(walls.len() as u64) as usize];
                let before = kinds(&s);
                match next(5) {
                    0 if walls.len() > 4 => {
                        s.selection = vec![pick.0];
                        s.delete_selection(1);
                    }
                    0 | 1 => draw(&mut s, HouseTool::InteriorWall, &[(a.x, a.y), (b.x, b.y)]),
                    _ => {
                        s.selection = vec![pick.0];
                        drag(&mut s, pick.1, pick.1 + (b - a) / 2.);
                    }
                }
                steps += usize::from(kinds(&s) != before);
                let closed: Vec<_> = rooms(&s)
                    .into_iter()
                    .filter(|o| !room_open(s.doc(), o))
                    .map(|o| (o.id, room_space(&o.kind).unwrap()))
                    .collect();
                for (i, (id, r)) in closed.iter().enumerate() {
                    for (other, q) in &closed[..i] {
                        let shared = r.overlap(q);
                        assert!(shared < 200., "{round}.{step}: {id:?} {other:?} {shared}");
                    }
                }
            }
            while steps > 0 {
                assert!(s.undo(2));
                steps -= 1;
            }
            assert_eq!(kinds(&s), start);
        }
    }
}
