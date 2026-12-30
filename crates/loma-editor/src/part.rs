//! Garden or House: which part of the design is being worked on. The other
//! part stays on the plan, faded, and can't be picked.

use loma_core::model::ObjectKind;

use crate::state::{EditorState, Mode};

/// The part of the design being worked on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Part {
    #[default]
    Garden,
    House,
}

/// What people switch between: the garden's or the house's design, or caring
/// for the garden.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Garden,
    House,
    Care,
}

impl EditorState {
    pub fn section(&self) -> Section {
        match (self.part(), self.mode()) {
            (Part::House, _) => Section::House,
            (Part::Garden, Mode::Design) => Section::Garden,
            (Part::Garden, Mode::Garden) => Section::Care,
        }
    }
}

/// True when objects of `kind` are worked on in `part`. House walls, doors,
/// windows, rooms and furniture belong to the house; labels and dimensions to
/// both; everything else to the garden.
pub fn in_part(kind: &ObjectKind, part: Part) -> bool {
    match kind {
        ObjectKind::Label { .. } | ObjectKind::Dimension { .. } | ObjectKind::Sensor { .. } => true,
        k if k.is_house() => part == Part::House,
        _ => part == Part::Garden,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::{NO, click, plant_at, state_with};
    use crate::tools::{Input, ToolKind};
    use loma_core::geometry::Point;
    use loma_core::model::ObjectKind;

    fn wall() -> ObjectKind {
        ObjectKind::Wall {
            start: Point::new(0., 0.),
            end: Point::new(4000., 0.),
            thickness: 300.,
            height: 2500.,
        }
    }

    fn label() -> ObjectKind {
        ObjectKind::Label {
            position: Point::new(0., 3000.),
            text: "x".into(),
            size: 300.,
        }
    }

    #[test]
    fn what_belongs_where() {
        assert!(in_part(&wall(), Part::House) && !in_part(&wall(), Part::Garden));
        let p = plant_at(0., 0., 500.);
        assert!(in_part(&p, Part::Garden) && !in_part(&p, Part::House));
        assert!(in_part(&label(), Part::Garden) && in_part(&label(), Part::House));
    }

    #[test]
    fn three_sections_from_part_and_mode() {
        let mut s = state_with(vec![wall(), plant_at(0., 0., 500.)]);
        assert_eq!(s.section(), Section::Garden);
        s.set_part(Part::House);
        assert_eq!(s.section(), Section::House);
        s.set_part(Part::Garden);
        s.set_mode(Mode::Garden);
        assert_eq!(s.section(), Section::Care);
    }

    #[test]
    fn only_the_current_part_can_be_picked() {
        let mut s = state_with(vec![wall(), plant_at(2000., 2000., 600.), label()]);
        assert_eq!(s.part(), Part::Garden);
        click(&mut s, Point::new(2000., 0.), NO);
        assert!(
            s.selection.is_empty(),
            "a house wall can't be picked in Garden"
        );
        click(&mut s, Point::new(2000., 2000.), NO);
        assert_eq!(s.selection, vec![s.doc().objects[1].id]);
        s.set_part(Part::House);
        assert!(s.selection.is_empty());
        click(&mut s, Point::new(2000., 2000.), NO);
        assert!(s.selection.is_empty(), "a plant can't be picked in House");
        click(&mut s, Point::new(2000., 0.), NO);
        assert_eq!(s.selection, vec![s.doc().objects[0].id]);
        // labels belong to both
        click(&mut s, Point::new(0., 3000.), NO);
        assert_eq!(s.selection, vec![s.doc().objects[2].id]);
        // a marquee around everything picks only this part
        s.selection.clear();
        s.handle(Input::Down(Point::new(-1000., -1000.), NO), 1);
        s.handle(Input::Move(Point::new(5000., 5000.), NO), 1);
        s.handle(Input::Up(Point::new(5000., 5000.), NO), 1);
        let mut picked = s.selection.clone();
        picked.sort_by_key(|id| id.0);
        let mut want = vec![s.doc().objects[0].id, s.doc().objects[2].id];
        want.sort_by_key(|id| id.0);
        assert_eq!(picked, want);
    }

    #[test]
    fn switching_resets_the_tool_and_leaves_care() {
        let mut s = state_with(vec![]);
        s.set_tool(ToolKind::Text);
        s.set_mode(Mode::Garden);
        s.set_part(Part::House);
        assert_eq!(s.mode(), Mode::Design);
        assert_eq!(s.tool(), &ToolKind::Select);
        // no plant care in the house
        s.set_mode(Mode::Garden);
        assert_eq!(s.mode(), Mode::Design);
    }

    #[test]
    fn the_other_part_is_drawn_faded() {
        let s = state_with(vec![wall(), plant_at(2000., 2000., 600.)]);
        let items = crate::render::scene_in(s.doc(), &[], &[], Some(Part::Garden));
        assert!(
            items
                .iter()
                .filter(|i| i.id == s.doc().objects[0].id)
                .all(|i| i.faded)
        );
        assert!(
            items
                .iter()
                .filter(|i| i.id == s.doc().objects[1].id)
                .all(|i| !i.faded)
        );
        assert!(crate::render::scene(s.doc(), &[]).iter().all(|i| !i.faded));
    }

    #[test]
    fn snapping_still_sees_the_other_part() {
        let mut s = state_with(vec![wall()]);
        s.set_tool(ToolKind::Text);
        s.handle(Input::Move(Point::new(3990., 20.), NO), 1);
        assert_eq!(
            s.preview().snap.map(|r| r.point),
            Some(Point::new(4000., 0.))
        );
    }
}
