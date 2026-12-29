//! Working on one floor of a house at a time.

use std::borrow::Cow;

use loma_core::command::Command;
use loma_core::model::{Document, ObjectKind, StoreyId};
use loma_core::query::{floor_below, floor_view};

use crate::part::Part;
use crate::state::EditorState;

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

    /// The view, and the walls of the floor below to line up with.
    pub(crate) fn snap_view(&self) -> Cow<'_, Document> {
        let view = self.view();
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

    /// `cmd` with everything it adds put on the floor on screen.
    pub(crate) fn on_this_floor(&self, cmd: Command) -> Command {
        fn put(cmd: Command, floor: StoreyId) -> Command {
            match cmd {
                Command::Insert { mut object, index } => {
                    object.storey.get_or_insert(floor);
                    Command::Insert { object, index }
                }
                Command::Batch { commands } => Command::Batch {
                    commands: commands.into_iter().map(|c| put(c, floor)).collect(),
                },
                other => other,
            }
        }
        match self.floor() {
            Some(floor) => put(cmd, floor),
            None => cmd,
        }
    }
}

#[cfg(test)]
mod tests {
    use loma_core::command::Command;
    use loma_core::geometry::Point;
    use loma_core::model::{Object, ObjectId, ObjectKind, Storey, StoreyId};
    use loma_core::query::SnapKind;

    use crate::catalog::{HouseTool, house_tool};
    use crate::part::Part;
    use crate::state::EditorState;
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
}
