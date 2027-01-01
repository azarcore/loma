//! Working on one floor of a house at a time.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use loma_core::command::Command;
use loma_core::geometry::Point;
use loma_core::model::{
    CEILING_MAX, CEILING_MIN, DEFAULT_CEILING, Document, MAX_FLOORS, Object, ObjectId, ObjectKind,
    Storey, StoreyId, ceiling_below_floor,
};
use loma_core::query::{floor_below, floor_view, outer_walls};
use loma_core::units::{format_length, parse_length};

use crate::inspector::FieldError;
use crate::part::{Part, in_part};
use crate::render::RenderItem;
use crate::state::EditorState;
use crate::strings::EN;

/// Heights this close (mm) are the same.
const SAME_HEIGHT: f64 = 0.01;

/// What a floor is called: what the person typed, else by where it is.
pub fn floor_name(doc: &Document, floor: Option<StoreyId>) -> String {
    let at = floor.and_then(|id| doc.storeys.iter().position(|s| s.id == id));
    match at.map(|i| (i + 1, &doc.storeys[i].name)) {
        None => EN.floor_ground.into(),
        Some((_, name)) if !name.is_empty() => name.clone(),
        Some((n, _)) => name_by_place(n),
    }
}

/// Whether the design may have one more floor.
pub(crate) fn room_for_a_floor(doc: &Document) -> bool {
    doc.storeys.len() + 1 < MAX_FLOORS
}

fn name_by_place(n: usize) -> String {
    match n {
        1 => EN.floor_first.into(),
        2 => EN.floor_second.into(),
        3 => EN.floor_third.into(),
        n => EN.floor_n.replace("{n}", &n.to_string()),
    }
}

/// How high a wall or room is.
fn height_mut(kind: &mut ObjectKind) -> Option<&mut f64> {
    match kind {
        ObjectKind::Wall { height, .. } | ObjectKind::Room { height, .. } => Some(height),
        _ => None,
    }
}

fn tallest_wall(doc: &Document, floor: Option<StoreyId>) -> Option<f64> {
    doc.objects
        .iter()
        .filter(|o| o.storey == floor)
        .filter_map(|o| match o.kind {
            ObjectKind::Wall { height, .. } => Some(height),
            _ => None,
        })
        .max_by(f64::total_cmp)
}

/// How a house has floors: the ground's ceiling and the floors above.
struct Floors {
    ground: Option<f64>,
    above: Vec<Storey>,
}

impl Floors {
    /// Those of `doc` once `cmd` is done.
    fn after(doc: &Document, cmd: &Command) -> Floors {
        fn set(cmd: &Command) -> Option<Floors> {
            match cmd {
                Command::SetStoreys {
                    ground_ceiling,
                    storeys,
                } => Some(Floors {
                    ground: *ground_ceiling,
                    above: storeys.clone(),
                }),
                Command::Batch { commands } => commands.iter().rev().find_map(set),
                _ => None,
            }
        }
        set(cmd).unwrap_or_else(|| Floors {
            ground: doc.ground_ceiling,
            above: doc.storeys.clone(),
        })
    }

    /// The ceiling of a floor with another on top of it; None for the top one.
    fn lid(&self, floor: Option<StoreyId>) -> Option<f64> {
        ceiling_below_floor(self.ground, &self.above, floor)
    }

    fn command(self) -> Command {
        Command::SetStoreys {
            ground_ceiling: self.ground,
            storeys: self.above,
        }
    }
}

impl EditorState {
    /// The floor on screen; None: the ground, which the garden is always on.
    pub fn floor(&self) -> Option<StoreyId> {
        self.floor
            .filter(|f| self.part() == Part::House && self.doc().storey(*f).is_some())
    }

    /// Go to a floor (None: the ground), letting go of what was going on.
    pub fn set_floor(&mut self, floor: Option<StoreyId>) {
        if floor == self.floor() || floor.is_some_and(|f| self.doc().storey(f).is_none()) {
            return;
        }
        self.show_floor(floor);
    }

    pub(crate) fn show_floor(&mut self, floor: Option<StoreyId>) {
        self.floor = floor;
        self.selection.clear();
        self.notice = None;
        self.node = None;
        self.cancel_gesture();
    }

    /// The design as it is worked on: the garden and the floor on screen.
    pub fn view(&self) -> Cow<'_, Document> {
        floor_view(self.doc(), self.floor())
    }

    /// The floor above or below the one on screen, in House.
    fn floor_beside(&self, up: bool) -> Option<Option<StoreyId>> {
        if self.part() != Part::House {
            return None;
        }
        let storeys = &self.doc().storeys;
        let here = self.floor();
        let at = storeys.iter().position(|s| Some(s.id) == here);
        if up {
            storeys.get(at.map_or(0, |i| i + 1)).map(|s| Some(s.id))
        } else {
            at.map(|i| i.checked_sub(1).map(|i| storeys[i].id))
        }
    }

    pub fn can_step_floor(&self, up: bool) -> bool {
        self.floor_beside(up).is_some()
    }

    /// Go one floor up or down; false when there is none that way.
    pub fn step_floor(&mut self, up: bool) -> bool {
        let Some(to) = self.floor_beside(up) else {
            return false;
        };
        self.set_floor(to);
        true
    }

    /// The design's name, with the floor shown when the house has several.
    pub fn plan_title(&self) -> String {
        let doc = self.doc();
        if doc.storeys.is_empty() || self.part() != Part::House {
            return doc.name.clone();
        }
        format!("{}, {}", doc.name, floor_name(doc, self.floor()))
    }

    /// Outlines of the walls on the floor below, to draw faintly.
    pub fn walls_below(&self) -> Vec<RenderItem> {
        match self.floor() {
            Some(floor) => crate::render::below(self.doc(), floor),
            None => Vec::new(),
        }
    }

    /// The stairs that come up to the floor on screen: only to look at.
    pub fn stairs_below(&self) -> Vec<RenderItem> {
        self.floor()
            .map(|floor| crate::render::stairs_up_to(self.doc(), floor))
            .unwrap_or_default()
    }

    /// Where stairs coming up open the floor on screen.
    pub fn wells(&self) -> Vec<Vec<Point>> {
        loma_core::query::stairwells(self.doc(), self.floor())
    }

    /// Everything on the plan, bottom to top: what is on the floor on screen,
    /// with the stairs that come up to it over its rooms.
    pub fn plan_items(&self, selection: &[ObjectId]) -> Vec<RenderItem> {
        let part = Some(self.part());
        let mut items = crate::render::scene_in(&self.view(), &self.wells(), selection, part);
        let stairs = self.stairs_below();
        if !stairs.is_empty() {
            let in_room = |i: &RenderItem| i.class.starts_with("room");
            let on_floor =
                |i: &RenderItem| (self.doc().object(i.id)).is_some_and(|o| o.kind.is_house());
            let at = (items.iter().rposition(in_room).map(|i| i + 1))
                .or_else(|| items.iter().position(on_floor))
                .unwrap_or(items.len());
            items.splice(at..at, stairs);
        }
        if self.part() == Part::House {
            let roofs = loma_core::query::shown_roofs(self.doc());
            let here = roofs.iter().filter(|r| r.floor == self.floor());
            items.extend(here.flat_map(|r| crate::roof_drawing::items(r, selection)));
        }
        items
    }

    /// The view, and the walls of the floor below to line up with.
    pub(crate) fn snap_view(&self) -> Cow<'_, Document> {
        let mut view = self.view();
        let roof = |o: &Object| matches!(o.kind, ObjectKind::Roof { .. });
        if view.objects.iter().any(roof) {
            // the walls under it are what to line up with: its own corners
            // lie at their outer faces, and aren't drawn
            view.to_mut().objects.retain(|o| !roof(o));
        }
        let Some(floor) = self.floor() else {
            return view;
        };
        let below = floor_below(self.doc(), floor);
        let mut view = view.into_owned();
        view.objects.extend(
            (self.doc().objects.iter())
                .filter(|o| o.storey == below && matches!(o.kind, ObjectKind::Wall { .. }))
                .cloned(),
        );
        Cow::Owned(view)
    }

    /// `cmd` with everything it adds for the house put on the floor on screen,
    /// and nothing in it higher than a floor with another above it.
    pub(crate) fn on_this_floor(&self, cmd: Command) -> Command {
        fn put(cmd: Command, floor: Option<StoreyId>, floors: &Floors) -> Command {
            let fitted = |mut o: Object| {
                if let Some(lid) = floors.lid(o.storey)
                    && let Some(h) = height_mut(&mut o.kind)
                {
                    *h = h.min(lid);
                }
                o
            };
            match cmd {
                Command::Insert { mut object, index } => {
                    if in_part(&object.kind, Part::House) {
                        object.storey = object.storey.or(floor);
                    }
                    let object = fitted(object);
                    Command::Insert { object, index }
                }
                Command::Replace { object } => Command::Replace {
                    object: fitted(object),
                },
                Command::Batch { commands } => Command::Batch {
                    commands: (commands.into_iter())
                        .map(|c| put(c, floor, floors))
                        .collect(),
                },
                other => other,
            }
        }
        let floors = Floors::after(self.doc(), &cmd);
        if floors.above.is_empty() {
            return cmd;
        }
        put(cmd, self.floor(), &floors)
    }

    fn floors(&self) -> Floors {
        Floors {
            ground: self.doc().ground_ceiling,
            above: self.doc().storeys.clone(),
        }
    }

    pub fn can_add_floor(&self) -> bool {
        room_for_a_floor(self.doc())
    }

    /// Add a floor on top, with the outer walls of the one below, and go
    /// there. False when there can't be more.
    pub fn add_floor(&mut self, now_ms: i64) -> bool {
        if !self.can_add_floor() {
            return false;
        }
        let doc = self.doc();
        let below = doc.storeys.last().map(|s| s.id);
        let new = Storey {
            id: StoreyId::new(),
            name: String::new(),
            ceiling: DEFAULT_CEILING,
        };
        let (id, height) = (new.id, new.ceiling);

        // the floor below reaches up to its tallest wall
        let mut floors = self.floors();
        let tallest = tallest_wall(doc, below);
        match floors.above.last_mut() {
            None => floors.ground = Some(in_range(tallest.unwrap_or(DEFAULT_CEILING))),
            Some(s) => s.ceiling = in_range(tallest.unwrap_or(0.0).max(s.ceiling)),
        }
        floors.above.push(new);
        let lid = floors.lid(below).unwrap_or(CEILING_MAX);

        let too_tall = (doc.objects.iter())
            .filter(|o| o.storey == below)
            .filter(|o| height_mut(&mut o.kind.clone()).is_some_and(|h| *h > lid))
            .map(|o| Command::Replace { object: o.clone() });
        let outer = outer_walls(doc, below);
        let top = doc.objects.len();
        let walls = (outer.iter().filter_map(|w| doc.object(*w)))
            .enumerate()
            .map(|(i, wall)| {
                let mut object = Object {
                    id: ObjectId::new(),
                    revision: 0,
                    locked: false,
                    storey: Some(id),
                    ..wall.clone()
                };
                if let Some(h) = height_mut(&mut object.kind) {
                    *h = height;
                }
                Command::Insert {
                    object,
                    index: top + i,
                }
            });
        // the roof goes up with the walls it stood on
        let roofs = crate::roofs::moved_to(doc, below, Some(id));
        let mut commands: Vec<Command> = too_tall.chain(walls).chain(roofs).collect();
        commands.insert(0, floors.command());
        let empty = outer.is_empty();
        if !self.execute(Command::Batch { commands }, now_ms) {
            return false;
        }
        self.show_floor(Some(id));
        if empty {
            self.notice = Some(EN.floor_empty);
        }
        true
    }

    /// Delete a floor and everything on it; those above come down one.
    pub fn delete_floor(&mut self, id: StoreyId, now_ms: i64) {
        let mut floors = self.floors();
        let Some(at) = floors.above.iter().position(|s| s.id == id) else {
            return;
        };
        floors.above.remove(at);
        if floors.above.is_empty() {
            floors.ground = None;
        }
        let below = floor_below(self.doc(), id);
        // the top floor's roof comes down onto the one below
        let top = at == floors.above.len();
        let roofs = match top {
            true => crate::roofs::moved_to(self.doc(), Some(id), below),
            false => Vec::new(),
        };
        let commands = (self.doc().objects.iter())
            .filter(|o| o.storey == Some(id))
            .filter(|o| !(top && matches!(o.kind, ObjectKind::Roof { .. })))
            .map(|o| Command::Delete { id: o.id })
            .chain(roofs)
            .chain([floors.command()])
            .collect();
        let shown = self.floor;
        if self.execute(Command::Batch { commands }, now_ms) {
            self.show_floor(if shown == Some(id) { below } else { shown });
            self.notice = Some(EN.floor_deleted);
        }
    }

    /// Name a floor; no name, or the one it has by its place, goes back to that.
    pub fn rename_floor(&mut self, id: StoreyId, name: &str, now_ms: i64) {
        let name = name.trim();
        let mut floors = self.floors();
        let Some(at) = floors.above.iter().position(|s| s.id == id) else {
            return;
        };
        let name = if name == name_by_place(at + 1) {
            ""
        } else {
            name
        };
        if floors.above[at].name != name {
            floors.above[at].name = name.into();
            self.execute(floors.command(), now_ms);
        }
    }

    /// Change how high a floor is (kept within 1.80–6 m). Its walls and rooms
    /// that were as high as it follow, and with a floor above it none stays
    /// higher.
    pub fn set_ceiling(
        &mut self,
        floor: Option<StoreyId>,
        input: &str,
        now_ms: i64,
    ) -> Result<(), FieldError> {
        let doc = self.doc();
        let old = doc.ceiling(floor);
        let mut floors = self.floors();
        // what's shown is rounded: left as it is, it mustn't become the value
        if floors.above.is_empty() || input.trim() == format_length(old, doc.units) {
            return Ok(());
        }
        let value = parse_length(input, doc.units).map_err(|_| FieldError::NotALength)?;
        if value <= 0.0 {
            return Err(FieldError::MustBePositive);
        }
        let new = in_range(value);
        if new == old {
            return Ok(());
        }
        match floor {
            None => floors.ground = Some(new),
            Some(id) => match floors.above.iter_mut().find(|s| s.id == id) {
                Some(s) => s.ceiling = new,
                None => return Ok(()),
            },
        }
        let lid = floors.lid(floor);
        let follows = |mut o: Object| {
            let h = height_mut(&mut o.kind)?;
            if (*h - old).abs() < SAME_HEIGHT || lid.is_some_and(|lid| *h > lid) {
                *h = new;
                Some(Command::Replace { object: o })
            } else {
                None
            }
        };
        let moved: Vec<Command> = (doc.objects.iter())
            .filter(|o| o.storey == floor)
            .filter_map(|o| follows(o.clone()))
            .collect();
        let commands = [floors.command()].into_iter().chain(moved).collect();
        self.execute(Command::Batch { commands }, now_ms);
        Ok(())
    }

    /// After Undo or Redo: go to a floor it changed, unless it changed the one
    /// on screen (or only the garden, which every floor shows).
    pub(crate) fn go_to_change(&mut self, before: &Before) {
        let doc = self.doc();
        let here = self.floor.filter(|f| doc.storey(*f).is_some());
        let back = (doc.storeys.iter()).find(|s| before.storeys.iter().all(|b| b.id != s.id));
        let to = if here != self.floor {
            // the floor on screen is gone: the one it stood on
            let at = (before.storeys.iter()).position(|s| Some(s.id) == self.floor);
            (before.storeys[..at.unwrap_or(0)].iter().rev())
                .map(|s| s.id)
                .find(|id| doc.storey(*id).is_some())
        } else if self.part() == Part::Garden {
            here // the floor to come back to
        } else if let Some(new) = back {
            Some(new.id)
        } else {
            let was: HashMap<ObjectId, &Object> =
                before.objects.iter().map(|o| (o.id, o)).collect();
            let now: HashSet<ObjectId> = doc.objects.iter().map(|o| o.id).collect();
            let changed: Vec<Option<StoreyId>> = (doc.objects.iter())
                .filter(|o| was.get(&o.id).is_none_or(|b| *b != *o))
                .chain(before.objects.iter().filter(|o| !now.contains(&o.id)))
                .filter(|o| in_part(&o.kind, Part::House))
                .map(|o| o.storey)
                // not to a floor that went with its things
                .filter(|f| f.is_none_or(|f| doc.storey(f).is_some()))
                .chain(
                    (doc.storeys.iter().zip(&before.storeys))
                        .filter(|(a, b)| a != b)
                        .map(|(a, _)| Some(a.id)),
                )
                .chain((doc.ground_ceiling != before.ground_ceiling).then_some(None))
                .collect();
            match changed.first() {
                Some(first) if !changed.contains(&here) => *first,
                _ => here,
            }
        };
        if to != self.floor {
            self.show_floor(to);
        }
    }

    /// What `go_to_change` compares with.
    pub(crate) fn before_change(&self) -> Before {
        Before {
            storeys: self.doc().storeys.clone(),
            ground_ceiling: self.doc().ground_ceiling,
            objects: self.doc().objects.clone(),
        }
    }
}

/// The house before Undo or Redo.
pub(crate) struct Before {
    storeys: Vec<Storey>,
    ground_ceiling: Option<f64>,
    objects: Vec<Object>,
}

fn in_range(ceiling: f64) -> f64 {
    ceiling.clamp(CEILING_MIN, CEILING_MAX)
}

#[cfg(test)]
mod tests {
    use loma_core::command::Command;
    use loma_core::geometry::Point;
    use loma_core::model::{Object, ObjectId, ObjectKind, Storey, StoreyId};
    use loma_core::query::SnapKind;

    use super::floor_name;
    use crate::catalog::{HouseTool, house_tool};
    use crate::inspector::{Field, FieldError};
    use crate::part::Part;
    use crate::state::EditorState;
    use crate::strings::EN;
    use crate::test_util::{NO, click, plant_at, state_with};
    use crate::tools::{Input, Key, Modifiers, ToolKind};

    const ALT: Modifiers = Modifiers {
        shift: false,
        alt: true,
        ctrl: false,
    };

    fn p(x: f64, y: f64) -> Point {
        Point::new(x, y)
    }

    fn draw(s: &mut EditorState, tool: HouseTool, points: &[(f64, f64)]) {
        s.set_tool(house_tool(tool));
        for q in points {
            click(s, p(q.0, q.1), ALT);
        }
        s.handle(Input::Key(Key::Enter, NO), 1);
        s.set_tool(ToolKind::Select);
        s.selection.clear();
    }

    /// Outer walls, 300 thick, from (0, 0) to (5000, 4000).
    fn boxed(s: &mut EditorState) {
        let ring = [(0., 0.), (5000., 0.), (5000., 4000.), (0., 4000.), (0., 0.)];
        draw(s, HouseTool::ExteriorWall, &ring);
    }

    fn set_storeys(s: &mut EditorState, ceilings: &[f64]) -> Vec<StoreyId> {
        let storeys: Vec<Storey> = ceilings
            .iter()
            .map(|c| Storey {
                id: StoreyId::new(),
                name: String::new(),
                ceiling: *c,
            })
            .collect();
        let ids = storeys.iter().map(|s| s.id).collect();
        let cmd = Command::SetStoreys {
            ground_ceiling: Some(2500.),
            storeys,
        };
        assert!(s.execute(cmd, 1));
        ids
    }

    /// The same 5 × 4 m house on the ground and on a 2.40 m first floor, which
    /// is on screen.
    fn two_floors() -> (EditorState, StoreyId) {
        let mut s = state_with(vec![plant_at(9000., 2000., 600.)]);
        s.set_part(Part::House);
        boxed(&mut s);
        let up = set_storeys(&mut s, &[2400.])[0];
        s.set_floor(Some(up));
        boxed(&mut s);
        (s, up)
    }

    fn on(s: &EditorState, floor: Option<StoreyId>) -> Vec<Object> {
        let objects = s.doc().objects.iter();
        objects.filter(|o| o.storey == floor).cloned().collect()
    }

    fn rooms(objects: &[Object]) -> usize {
        let is = |o: &&Object| matches!(o.kind, ObjectKind::Room { .. });
        objects.iter().filter(is).count()
    }

    fn drag(s: &mut EditorState, from: Point, to: Point) {
        s.handle(Input::Down(from, ALT), 1);
        s.handle(Input::Move(from.midpoint(to), ALT), 1);
        s.handle(Input::Move(to, ALT), 1);
        s.handle(Input::Up(to, ALT), 1);
    }

    #[test]
    fn only_the_floor_on_screen_is_picked() {
        let (mut s, up) = two_floors();
        assert_eq!(rooms(&on(&s, None)), 1);
        assert_eq!(rooms(&on(&s, Some(up))), 1);
        for floor in [Some(up), None] {
            s.set_floor(floor);
            let mine: Vec<ObjectId> = on(&s, floor).iter().map(|o| o.id).collect();
            click(&mut s, p(2500., 0.), NO);
            assert_eq!(s.selection.len(), 1);
            assert!(mine.contains(&s.selection[0]));
            s.handle(Input::DoubleClick(p(2500., 0.), NO), 1);
            assert_eq!(s.selection.len(), 4, "the run is this floor's own");
            assert!(s.selection.iter().all(|id| mine.contains(id)));
            s.selection.clear();
            drag(&mut s, p(-900., -900.), p(6000., 5000.));
            assert_eq!(s.selection.len(), 5, "four walls and their room");
            assert!(s.selection.iter().all(|id| mine.contains(id)));
        }
        s.set_floor(Some(up));
        assert!(s.selection.is_empty(), "changing floor lets go");
        let ground = on(&s, None);
        drag(&mut s, p(-900., -900.), p(6000., 5000.));
        s.delete_selection(1);
        assert_eq!(on(&s, None), ground);
        assert!(on(&s, Some(up)).is_empty());
    }

    #[test]
    fn a_dragged_wall_moves_its_own_floor() {
        for down in [false, true] {
            let (mut s, up) = two_floors();
            let (floor, other) = if down {
                (None, Some(up))
            } else {
                (Some(up), None)
            };
            s.set_floor(floor);
            draw(
                &mut s,
                HouseTool::InteriorWall,
                &[(2500., 0.), (2500., 4000.)],
            );
            let still = on(&s, other);
            drag(&mut s, p(1200., 0.), p(1200., -500.));
            assert_eq!(on(&s, other), still);
            let mine = on(&s, floor);
            assert_eq!(rooms(&mine), 2);
            let top = |o: &Object| match o.kind {
                ObjectKind::Wall { start, end, .. } => start.y.min(end.y),
                _ => 0.,
            };
            // the dragged wall, the two beside it and the inner one
            assert_eq!(mine.iter().filter(|o| top(o) == -500.).count(), 4);
        }
    }

    #[test]
    fn rooms_form_on_their_floor() {
        let (mut s, up) = two_floors();
        let before = s.doc().objects.len();
        draw(
            &mut s,
            HouseTool::InteriorWall,
            &[(2500., 0.), (2500., 4000.)],
        );
        assert_eq!(rooms(&on(&s, Some(up))), 2);
        assert_eq!(rooms(&on(&s, None)), 1);
        assert!(s.undo(1));
        assert_eq!(s.doc().objects.len(), before, "one step");
        // a room lies under its walls
        let first = on(&s, Some(up)).remove(0);
        assert!(matches!(first.kind, ObjectKind::Room { .. }));
    }

    #[test]
    fn new_things_belong_to_the_floor() {
        let (mut s, up) = two_floors();
        let heights: Vec<f64> = on(&s, Some(up))
            .iter()
            .filter_map(|o| match o.kind {
                ObjectKind::Wall { height, .. } | ObjectKind::Room { height, .. } => Some(height),
                _ => None,
            })
            .collect();
        assert_eq!(heights, [2400.; 5], "as high as the floor");
        let n = on(&s, Some(up)).len();
        s.set_tool(house_tool(HouseTool::Door));
        click(&mut s, p(2500., 0.), ALT);
        s.set_tool(ToolKind::Furniture(
            crate::catalog::furniture_def("bath").unwrap(),
        ));
        click(&mut s, p(2500., 2000.), ALT);
        s.set_tool(ToolKind::Text);
        click(&mut s, p(1000., 1000.), ALT);
        s.set_tool(ToolKind::Dimension);
        click(&mut s, p(1000., 1000.), ALT);
        click(&mut s, p(2000., 1000.), ALT);
        assert_eq!(on(&s, Some(up)).len(), n + 4);
        s.duplicate_selection(1);
        assert_eq!(on(&s, Some(up)).len(), n + 5);
        // a room drawn by hand, away from any wall
        draw(
            &mut s,
            HouseTool::Room,
            &[(9000., 0.), (9900., 0.), (9900., 900.), (9000., 0.)],
        );
        let drawn = s.doc().objects.iter().find_map(|o| match &o.kind {
            ObjectKind::Room {
                seed: None, height, ..
            } => Some((o.storey, *height)),
            _ => None,
        });
        assert_eq!(drawn, Some((Some(up), 2400.)));
    }

    #[test]
    fn drawing_snaps_to_the_walls_below() {
        let mut s = state_with(vec![]);
        s.set_part(Part::House);
        s.snap_grid = false;
        boxed(&mut s);
        s.set_tool(ToolKind::Furniture(
            crate::catalog::furniture_def("bath").unwrap(),
        ));
        click(&mut s, p(2500., 2000.), ALT);
        let ids = set_storeys(&mut s, &[2500., 2500.]);
        s.set_floor(Some(ids[1]));
        draw(
            &mut s,
            HouseTool::InteriorWall,
            &[(8000., 0.), (8000., 4000.)],
        );
        s.set_floor(Some(ids[0]));
        let snap = |s: &EditorState, x, y| s.snap_point(p(x, y), NO, &[]);
        assert_eq!(snap(&s, 5030., 4030.).point, p(5000., 4000.));
        // not to furniture down there, nor to the floor above
        assert_eq!(snap(&s, 1650., 1650.).kind, SnapKind::None);
        assert_eq!(snap(&s, 8030., 30.).kind, SnapKind::None);
        // two floors up, the ground is out of reach
        s.set_floor(Some(ids[1]));
        assert_eq!(snap(&s, 5030., 4030.).kind, SnapKind::None);
    }

    #[test]
    fn garden_is_the_ground() {
        let (mut s, up) = two_floors();
        s.set_part(Part::Garden);
        assert_eq!(s.floor(), None);
        s.set_tool(ToolKind::Text);
        click(&mut s, p(9000., 9000.), ALT);
        assert_eq!(s.doc().objects.last().unwrap().storey, None);
        s.set_part(Part::House);
        assert_eq!(s.floor(), Some(up));
        s.set_floor(Some(StoreyId::new()));
        assert_eq!(s.floor(), Some(up), "no such floor");
    }

    #[test]
    fn stacking_order_changes_on_the_floor_only() {
        use crate::layers::ZOrder;
        let (mut s, up) = two_floors();
        let bath = || ToolKind::Furniture(crate::catalog::furniture_def("bath").unwrap());
        for floor in [Some(up), None, Some(up)] {
            s.set_floor(floor);
            s.set_tool(bath());
            click(&mut s, p(2500., 2000.), ALT);
        }
        let baths = |s: &EditorState| -> Vec<ObjectId> {
            let is = |o: &&Object| matches!(o.kind, ObjectKind::Furniture { .. });
            on(s, Some(up)).iter().filter(is).map(|o| o.id).collect()
        };
        let (was, ground) = (baths(&s), on(&s, None));
        s.selection = vec![was[0]];
        s.reorder_selection(ZOrder::Forward, 1);
        assert_eq!(baths(&s), [was[1], was[0]], "one step is one step seen");
        s.reorder_selection(ZOrder::Backward, 1);
        assert_eq!(baths(&s), was);
        assert_eq!(on(&s, None), ground);
    }

    fn put_wall(s: &mut EditorState, a: Point, b: Point, height: f64) -> ObjectId {
        let kind = ObjectKind::Wall {
            start: a,
            end: b,
            thickness: 100.,
            height,
        };
        let object = Object::new("w", kind, s.doc().layers[0].id);
        let (id, index) = (object.id, s.doc().objects.len());
        assert!(s.execute(Command::Insert { object, index }, 1));
        id
    }

    fn height(o: &Object) -> Option<f64> {
        match o.kind {
            ObjectKind::Wall { height, .. } => Some(height),
            _ => None,
        }
    }

    fn heights(s: &EditorState, floor: Option<StoreyId>) -> Vec<f64> {
        on(s, floor).iter().filter_map(height).collect()
    }

    /// The 5 × 4 m house on the ground.
    fn ground_house() -> EditorState {
        let mut s = state_with(vec![]);
        s.set_part(Part::House);
        boxed(&mut s);
        s
    }

    fn saved(s: &EditorState) -> String {
        let mut d = s.doc().clone();
        d.modified = 0;
        d.tombstones.clear();
        d.objects.iter_mut().for_each(|o| o.revision = 0);
        loma_core::io::to_json(&d).unwrap()
    }

    #[test]
    fn a_new_floor_copies_the_outer_walls() {
        let mut s = ground_house();
        draw(
            &mut s,
            HouseTool::InteriorWall,
            &[(2500., 0.), (2500., 4000.)],
        );
        s.set_tool(house_tool(HouseTool::Door));
        click(&mut s, p(1000., 0.), ALT);
        s.set_tool(ToolKind::Select);
        put_wall(&mut s, p(8000., 0.), p(9000., 0.), 2700.);
        let ground = on(&s, None);
        assert!(s.add_floor(1));
        let up = s.floor().expect("goes there");
        assert_eq!(s.doc().ground_ceiling, Some(2700.));
        assert_eq!(s.doc().storey(up).unwrap().ceiling, 2500.);
        assert_eq!(on(&s, None), ground);
        let new = on(&s, Some(up));
        assert_eq!(
            (heights(&s, Some(up)), rooms(&new), new.len()),
            (vec![2500.; 4], 1, 5)
        );
        for o in new.iter().filter(|o| height(o).is_some()) {
            assert!(matches!(
                o.kind,
                ObjectKind::Wall {
                    thickness: 300.,
                    ..
                }
            ));
        }
        assert!(s.undo(1));
        assert_eq!((s.floor(), s.doc().storeys.len()), (None, 0));
        assert_eq!(on(&s, None).len(), s.doc().objects.len());
        assert_eq!(s.doc().ground_ceiling, None);
    }

    #[test]
    fn a_floor_over_open_walls_starts_empty() {
        let mut s = state_with(vec![]);
        s.set_part(Part::House);
        draw(
            &mut s,
            HouseTool::ExteriorWall,
            &[(0., 0.), (5000., 0.), (5000., 4000.)],
        );
        assert!(s.add_floor(1));
        let up = s.floor();
        assert!(up.is_some() && on(&s, up).is_empty());
        assert_eq!(s.notice(), Some(EN.floor_empty));
    }

    #[test]
    fn floors_stop_at_ten() {
        let mut s = ground_house();
        for _ in 0..9 {
            assert!(s.can_add_floor() && s.add_floor(1));
        }
        assert!(!s.can_add_floor() && !s.add_floor(1));
        assert_eq!(s.doc().storeys.len(), 9);
        let mut names = vec![floor_name(s.doc(), None)];
        names.extend(
            s.doc()
                .storeys
                .iter()
                .map(|f| floor_name(s.doc(), Some(f.id))),
        );
        let want = [
            "Ground floor",
            "First floor",
            "Second floor",
            "Third floor",
            "Floor 4",
        ];
        assert_eq!(names[..5], want);
        assert_eq!(names[9], "Floor 9");
    }

    #[test]
    fn a_name_typed_wins_until_cleared() {
        let mut s = ground_house();
        s.add_floor(1);
        let up = s.floor().unwrap();
        let named = |s: &EditorState| floor_name(s.doc(), Some(up));
        s.rename_floor(up, "  Attic ", 1);
        assert_eq!(named(&s), "Attic");
        s.rename_floor(up, " ", 1);
        assert_eq!(named(&s), "First floor");
        // leaving the box as it is changes nothing, nor fixes the name
        let changes = s.change_count();
        s.rename_floor(up, "First floor", 1);
        assert_eq!(
            (s.change_count(), named(&s).as_str()),
            (changes, "First floor")
        );
        assert_eq!(s.doc().storeys[0].name, "");
    }

    #[test]
    fn changing_a_ceiling_takes_its_walls_along() {
        let mut s = ground_house();
        let low = put_wall(&mut s, p(8000., 0.), p(9000., 0.), 1200.);
        s.add_floor(1);
        let up = s.floor();
        s.set_floor(None);
        let mut locked = on(&s, None)
            .into_iter()
            .find(|o| height(o).is_some())
            .unwrap();
        locked.locked = true;
        s.replace_object(locked, 1).unwrap();
        let mut layer = s
            .doc()
            .layers
            .iter()
            .find(|l| l.name == "House")
            .unwrap()
            .clone();
        layer.visible = false;
        assert!(s.execute(Command::UpsertLayer { layer }, 1));
        let (upstairs, before) = (on(&s, up), s.doc().objects.clone());
        s.set_ceiling(None, "2.8 m", 1).unwrap();
        assert_eq!(heights(&s, None), [2800., 2800., 2800., 2800., 1200.]);
        assert_eq!(height(s.doc().object(low).unwrap()), Some(1200.));
        let room = on(&s, None).into_iter().find_map(|o| match o.kind {
            ObjectKind::Room { height, .. } => Some(height),
            _ => None,
        });
        assert_eq!(room, Some(2800.));
        assert_eq!(on(&s, up), upstairs);
        assert!(s.undo(1));
        let kinds = |o: &[Object]| o.iter().map(|o| o.kind.clone()).collect::<Vec<_>>();
        assert_eq!(kinds(&s.doc().objects), kinds(&before));
        assert_eq!(s.doc().ceiling(None), 2500.);
        assert_eq!(s.set_ceiling(None, "tall", 1), Err(FieldError::NotALength));
        assert_eq!(s.set_ceiling(None, "0", 1), Err(FieldError::MustBePositive));
        s.set_ceiling(None, "9 m", 1).unwrap();
        assert_eq!(s.doc().ceiling(None), 6000.);
    }

    #[test]
    fn a_wall_stays_under_the_floor_above() {
        let mut s = ground_house();
        s.add_floor(1);
        let up = s.floor();
        let taller = |s: &mut EditorState, floor| {
            s.set_floor(floor);
            let wall = on(s, floor)
                .into_iter()
                .find(|o| height(o).is_some())
                .unwrap();
            let id = wall.id;
            let units = s.doc().units;
            let wall = crate::inspector::apply_field(&wall, Field::Height, "3 m", units).unwrap();
            s.replace_object(wall, 1).unwrap();
            height(s.doc().object(id).unwrap())
        };
        assert_eq!(taller(&mut s, None), Some(2500.));
        assert_eq!(taller(&mut s, up), Some(3000.));
        // with a floor on top of it, it reaches up to that
        assert!(s.add_floor(1));
        assert_eq!(s.doc().ceiling(up), 3000.);
        // and a lower ceiling brings it down
        s.set_ceiling(up, "2.6 m", 1).unwrap();
        assert!(heights(&s, up).iter().all(|h| *h <= 2600.));
    }

    #[test]
    fn deleting_a_floor() {
        let mut s = ground_house();
        let before = saved(&s);
        s.add_floor(1);
        let first = s.floor().unwrap();
        s.add_floor(1);
        let second = s.floor().unwrap();
        s.set_floor(Some(first));
        s.delete_floor(first, 1);
        assert_eq!(s.notice(), Some(EN.floor_deleted));
        assert_eq!(s.floor(), None);
        assert!(on(&s, Some(first)).is_empty());
        assert_eq!(on(&s, Some(second)).len(), 5);
        assert_eq!(floor_name(s.doc(), Some(second)), "First floor");
        assert_eq!(s.doc().level(Some(second)), 2800.);
        s.set_floor(Some(second));
        s.delete_floor(second, 1);
        assert_eq!(saved(&s), before);
        assert!(s.undo(1));
        assert_eq!((s.floor(), on(&s, Some(second)).len()), (Some(second), 5));
    }

    #[test]
    fn undo_goes_to_the_floor_it_changed() {
        let mut s = ground_house();
        s.add_floor(1);
        let first = s.floor();
        draw(
            &mut s,
            HouseTool::InteriorWall,
            &[(2500., 0.), (2500., 4000.)],
        );
        s.set_floor(None);
        assert!(s.undo(1));
        assert_eq!(s.floor(), first);
        s.set_floor(None);
        assert!(s.redo(1));
        assert_eq!(s.floor(), first);
        assert!(s.undo(1) && s.undo(1));
        assert_eq!(s.floor(), None);
        assert!(s.redo(1));
        assert_eq!(s.floor(), first);
        s.add_floor(1);
        assert!(s.undo(1));
        assert_eq!(s.floor(), first, "the one it stood on");
        // a change on the floor on screen stays there
        s.set_floor(None);
        draw(
            &mut s,
            HouseTool::InteriorWall,
            &[(2500., 0.), (2500., 4000.)],
        );
        assert!(s.undo(1));
        assert_eq!(s.floor(), None);
    }

    #[test]
    fn a_floor_without_walls_comes_and_goes_too() {
        let mut s = state_with(vec![plant_at(9000., 2000., 600.)]);
        s.set_part(Part::House);
        s.add_floor(1);
        let up = s.floor();
        assert!(s.undo(1) && s.redo(1));
        assert_eq!((s.floor(), up.is_some()), (up, true));
        // plants show on every floor: undoing one is no reason to leave
        let mut plant = s.doc().objects[0].clone();
        plant.name = "Rose".into();
        s.replace_object(plant, 1).unwrap();
        assert!(s.undo(1));
        assert_eq!(s.floor(), up);
    }

    #[test]
    fn below_is_only_walls() {
        let mut s = ground_house();
        s.set_tool(ToolKind::Furniture(
            crate::catalog::furniture_def("bath").unwrap(),
        ));
        click(&mut s, p(2500., 2000.), ALT);
        let walls = heights(&s, None).len();
        s.add_floor(1);
        let first = s.floor();
        s.add_floor(1);
        assert_eq!(walls, 4);
        let ids = |s: &EditorState| -> Vec<ObjectId> {
            let items = s.walls_below();
            assert!(
                items
                    .iter()
                    .all(|i| i.class == "below-wall" && i.fill.is_none())
            );
            items.iter().map(|i| i.id).collect()
        };
        let walls_on = |s: &EditorState, floor| -> Vec<ObjectId> {
            let on = on(s, floor).into_iter();
            on.filter(|o| height(o).is_some()).map(|o| o.id).collect()
        };
        assert_eq!(ids(&s), walls_on(&s, first), "of the floor just below");
        s.set_floor(first);
        assert_eq!(ids(&s), walls_on(&s, None));
        // a hidden layer stays hidden
        let mut layer = s
            .doc()
            .layers
            .iter()
            .find(|l| l.name == "House")
            .unwrap()
            .clone();
        layer.visible = false;
        assert!(s.execute(Command::UpsertLayer { layer }, 1));
        assert!(ids(&s).is_empty());
        s.set_floor(None);
        assert!(ids(&s).is_empty());
    }

    #[test]
    fn a_step_up_or_down() {
        let mut s = ground_house();
        assert!(!s.step_floor(true) && !s.step_floor(false));
        s.add_floor(1);
        let first = s.floor();
        s.add_floor(1);
        assert!(!s.step_floor(true));
        assert!(s.step_floor(false));
        assert_eq!(s.floor(), first);
        assert!(s.step_floor(false) && !s.step_floor(false));
        assert_eq!(s.floor(), None);
        assert!(s.step_floor(true));
        assert_eq!(s.floor(), first);
        s.set_part(Part::Garden);
        assert!(!s.step_floor(true));
    }

    #[test]
    fn a_printed_plan_names_its_floor() {
        let mut s = ground_house();
        assert_eq!(s.plan_title(), "g");
        s.add_floor(1);
        assert_eq!(s.plan_title(), "g, First floor");
        s.set_floor(None);
        assert_eq!(s.plan_title(), "g, Ground floor");
        s.set_part(Part::Garden);
        assert_eq!(s.plan_title(), "g");
    }

    #[test]
    fn a_floor_going_or_coming_elsewhere_leaves_you_where_you_are() {
        let mut s = ground_house();
        s.add_floor(1);
        let first = s.floor();
        s.add_floor(1);
        let second = s.floor().unwrap();
        s.set_floor(first);
        assert!(s.undo(1));
        assert_eq!(s.floor(), first, "adding the one above undone");
        assert!(s.redo(1));
        assert_eq!(s.floor(), Some(second), "it is back: go and see");
        s.delete_floor(second, 1);
        assert!(s.undo(1));
        s.set_floor(first);
        assert!(s.redo(1));
        assert_eq!(s.floor(), first, "deleting the one above redone");
    }

    #[test]
    fn undo_in_the_garden_keeps_the_floor_left() {
        let (mut s, up) = two_floors();
        s.set_part(Part::Garden);
        s.set_tool(ToolKind::Text);
        click(&mut s, p(9000., 9000.), ALT);
        assert!(s.undo(1));
        s.set_part(Part::House);
        assert_eq!(s.floor(), Some(up));
    }

    #[test]
    fn a_tap_in_care_misses_what_is_upstairs() {
        let mut s = state_with(vec![plant_at(2000., 2000., 600.)]);
        let plant = s.doc().objects[0].id;
        s.set_part(Part::House);
        s.add_floor(1);
        let kind = ObjectKind::Sensor {
            device: "demo-valve".into(),
            reading: None,
            position: p(2000., 2000.),
        };
        let object = Object::new("Valve", kind, s.doc().layers[0].id);
        assert!(s.execute(Command::Insert { object, index: 1 }, 1));
        assert!(s.doc().objects[1].storey.is_some());
        s.set_part(Part::Garden);
        s.set_mode(crate::state::Mode::Garden);
        s.garden_tap(p(2000., 2000.), false);
        assert_eq!(s.selection, [plant]);
    }
}
