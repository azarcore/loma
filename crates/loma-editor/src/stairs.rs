//! Stairs in the editor: placing and turning them, standing them against
//! walls, and what the panel says about them.

use kurbo::Vec2;
use loma_core::geometry::{Point, STAIR_GOING, STAIR_WIDTH, StairPlan, mend_stairs, stair_plan};
use loma_core::model::{
    Document, Object, ObjectId, ObjectKind, StairStyle, StoreyId, TurnSide, normalize_degrees,
};
use loma_core::query::{
    SnapSettings, climb, house_outlines, room_floor, snap, stairs_of, stairwells,
};
use loma_core::units::format_length;

use crate::handles::{Handle, HandleKind};
use crate::render::outline_in;
use crate::state::{EditorState, Gesture};
use crate::strings::EN;
use crate::tools::{Input, Key, Modifiers, Preview, ToolKind};

/// Stairs this far (mm) from a wall, or this far into it, go up to its face.
const REACH: f64 = 150.0;
const REACH_IN: f64 = 450.0;
/// How far out of line (degrees) a side and a wall may be to be flush.
const IN_LINE: f64 = 1.0;
/// Stairs being placed go up in steps of this many degrees.
const TURN_STEP: f64 = 15.0;
/// Over these, stairs are called steep (see `StairPlan::steep`).
const STEEP: f64 = 220.0;

fn new_stairs(foot: Point, rotation: f64) -> ObjectKind {
    ObjectKind::Stairs {
        foot,
        rotation,
        style: StairStyle::Straight,
        turn: TurnSide::Right,
        width: STAIR_WIDTH,
        going: STAIR_GOING,
        steps: None,
        turn_after: None,
    }
}

/// Which way `v` points, as a rotation: 0 up the plan, 90 to the right.
fn way(v: Vec2) -> f64 {
    normalize_degrees(v.x.atan2(-v.y).to_degrees())
}

fn whole(degrees: f64) -> f64 {
    normalize_degrees((degrees / TURN_STEP).round() * TURN_STEP)
}

/// The stairs tool: a click places stairs that start there; dragging before
/// letting go chooses which way they go up.
pub(crate) fn stairs_tool(s: &mut EditorState, input: Input, now_ms: i64) {
    let start = |s: &EditorState, p: Point, m: Modifiers| {
        // the foot is the middle of a step: on the grid, but not on a wall's line
        let settings = SnapSettings {
            grid: (s.snap_grid && !m.alt).then_some(s.grid),
            objects: false,
            radius: 0.0,
        };
        snap(s.doc(), p, &settings, &[]).point
    };
    let stairs = |s: &EditorState, foot: Point, press: Point, p: Point, m: Modifiers| {
        let v = p - press;
        let rotation = if v.hypot() > s.drag_threshold_mm() {
            whole(way(v))
        } else {
            0.0
        };
        let kind = new_stairs(foot, rotation);
        let by = s.flush(&kind, m);
        crate::objects::translate_kind(&kind, by)
    };
    let pressed = match s.gesture {
        Gesture::Stairs { foot, press } => Some((foot, press)),
        _ => None,
    };
    match input {
        Input::Down(p, m) => {
            let foot = start(s, p, m);
            s.gesture = Gesture::Stairs { foot, press: p };
            let kind = stairs(s, foot, p, p, m);
            s.preview.shapes = vec![outline_in(s.doc(), s.floor(), &kind)];
        }
        Input::Move(p, m) => {
            let (foot, press) = pressed.unwrap_or_else(|| (start(s, p, m), p));
            let kind = stairs(s, foot, press, p, m);
            s.preview.shapes = vec![outline_in(s.doc(), s.floor(), &kind)];
        }
        Input::Up(p, m) => {
            let Some((foot, press)) = pressed else { return };
            let kind = stairs(s, foot, press, p, m);
            s.gesture = Gesture::Idle;
            s.preview = Preview::default();
            if let Some(id) = crate::house_tools::insert_house(s, kind, EN.kind_stairs, now_ms) {
                // back to Select: the panel is where their shape is chosen
                s.set_tool(ToolKind::Select);
                s.selection = vec![id];
            }
        }
        Input::Key(Key::Escape, _) => s.cancel_gesture(),
        _ => {}
    }
}

/// A straight side of something, and the way out of it.
struct Side {
    from: Point,
    /// Along it, one unit long.
    along: Vec2,
    len: f64,
    out: Vec2,
}

fn side(a: Point, b: Point, inside: Point) -> Option<Side> {
    let v = b - a;
    let len = v.hypot();
    if len < 1.0 {
        return None;
    }
    let along = v / len;
    let n = Vec2::new(-along.y, along.x);
    let out = if n.dot(inside - a) > 0.0 { -n } else { n };
    Some(Side {
        from: a,
        along,
        len,
        out,
    })
}

/// The sides of `ring`, wherever it turns.
fn sides(ring: &[Point]) -> Vec<Side> {
    let ends = || (0..ring.len()).map(|i| (ring[i], ring[(i + 1) % ring.len()]));
    let turn: f64 = ends().map(|(a, b)| a.to_vec2().cross(b.to_vec2())).sum();
    ends()
        .filter_map(|(a, b)| {
            // inside is to the left or right of every side alike
            let v = b - a;
            side(a, b, a + Vec2::new(-v.y, v.x) * turn.signum())
        })
        .collect()
}

/// Stairs this near a wall (mm) stand against it.
const AGAINST: f64 = 1.0;

/// How far to move stairs so that they stand against the walls near them:
/// one, or two in a corner. None when none is near.
pub fn beside_walls(view: &Document, plan: &StairPlan) -> Option<Vec2> {
    let faces: Vec<Side> = house_outlines(view)
        .values()
        .flat_map(|w| {
            let middle = w.start.midpoint(w.end);
            [w.left, w.right].map(|[a, b]| side(a, b, middle))
        })
        .flatten()
        .collect();
    let sides = sides(&plan.outline);
    let opposite = -IN_LINE.to_radians().cos();
    // the nearest face to a side, once the stairs have moved by `by`:
    // (how far from it, the face)
    let nearest = |by: Vec2, but: Option<Vec2>| {
        let pairs = sides.iter().flat_map(|s| faces.iter().map(move |f| (s, f)));
        pairs
            .filter(|(s, f)| s.out.dot(f.out) <= opposite)
            .filter(|(_, f)| but.is_none_or(|b| b.dot(f.out).abs() < 0.5))
            .filter(|(s, f)| {
                let a = (s.from + by - f.from).dot(f.along);
                let b = a + s.len * s.along.dot(f.along);
                a.min(b) < f.len - 1.0 && a.max(b) > 1.0
            })
            .map(|(s, f)| {
                let away = |t: f64| (s.from + by + s.along * t - f.from).dot(f.out);
                (away(0.0).min(away(s.len)), f)
            })
            .filter(|(gap, _)| (-REACH_IN..=REACH).contains(gap))
            .min_by(|a, b| a.0.abs().total_cmp(&b.0.abs()))
    };
    let (gap, first) = nearest(Vec2::ZERO, None)?;
    let by = -first.out * gap;
    Some(match nearest(by, Some(first.out)) {
        // along the first wall, so they stay against it
        Some((gap, second)) => by - first.along * (gap / first.along.dot(second.out)),
        None => by,
    })
}

/// The one handle of stairs: it turns them about their foot, from beyond
/// where the first flight ends.
pub(crate) fn stair_handle(kind: &ObjectKind, plan: &StairPlan, offset: f64) -> Option<Handle> {
    let ObjectKind::Stairs { foot, rotation, .. } = kind else {
        return None;
    };
    let (sn, cs) = rotation.to_radians().sin_cos();
    let up = Vec2::new(sn, -cs);
    let far = plan
        .outline
        .iter()
        .map(|p| (*p - *foot).dot(up))
        .fold(0.0, f64::max);
    Some(Handle {
        kind: HandleKind::Rotate,
        at: *foot + up * (far + offset),
    })
}

/// Stairs turned about their foot by dragging from `at` to `target`.
pub(crate) fn turned(kind: &ObjectKind, at: Point, target: Point, steps: bool) -> ObjectKind {
    let mut out = kind.clone();
    if let ObjectKind::Stairs { foot, rotation, .. } = &mut out {
        let deg = *rotation + way(target - *foot) - way(at - *foot);
        *rotation = if steps {
            whole(deg)
        } else {
            normalize_degrees(deg)
        };
    }
    out
}

/// What the panel says about stairs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    pub lines: Vec<String>,
    /// Said when they are steep.
    pub steep: Option<String>,
}

pub fn facts(doc: &Document, object: &Object) -> Facts {
    let (Some(plan), ObjectKind::Stairs { going, .. }) = (stairs_of(doc, object), &object.kind)
    else {
        return Facts::default();
    };
    let length = |mm| format_length(mm, doc.units);
    let mut lines = vec![
        EN.stairs_steps_high
            .replace("{n}", &plan.steps.to_string())
            .replace("{height}", &length(plan.rise)),
    ];
    if doc.storeys.last().map(|s| s.id) == object.storey {
        let advice = if crate::floors::room_for_a_floor(doc) {
            EN.stairs_no_floor
        } else {
            EN.stairs_top_floor
        };
        lines.push(advice.to_string());
    }
    Facts {
        lines,
        steep: plan
            .steep(*going)
            .then(|| EN.stairs_steep.replace("{limit}", &length(STEEP))),
    }
}

/// A room's area (mm²) on the floor it is on, without what stairs coming up
/// from below open in it.
pub fn room_area_in(doc: &Document, room: &Object) -> f64 {
    let ObjectKind::Room { shape, holes, .. } = &room.kind else {
        return 0.0;
    };
    match room_floor(&room.kind, &stairwells(doc, room.storey)) {
        Some(left) => left.iter().map(|s| s.area()).sum(),
        None => crate::house::room_area(shape, holes),
    }
}

/// Steps before the landing of L stairs on `floor`, as they are worked out.
pub(crate) fn half_way(doc: &Document, floor: Option<StoreyId>, kind: &ObjectKind) -> Option<u32> {
    stair_plan(kind, climb(doc, floor)).map(|p| (p.steps - 2).div_ceil(2))
}

impl EditorState {
    /// How far stairs `kind` move to stand against the walls on screen.
    pub(crate) fn flush(&self, kind: &ObjectKind, m: Modifiers) -> Vec2 {
        if !self.guides_on(m) {
            return Vec2::ZERO;
        }
        stair_plan(kind, climb(self.doc(), self.floor()))
            .and_then(|plan| beside_walls(&self.view(), &plan))
            .unwrap_or_default()
    }

    /// Changed stairs with the numbers they are built with, and still beside
    /// the wall they stood against if their width changed. Anything else as it
    /// is.
    pub(crate) fn settled(&self, mut object: Object) -> Object {
        let climb = climb(self.doc(), object.storey);
        let plan_of = |kind: &ObjectKind| stair_plan(kind, climb);
        mend_stairs(&mut object.kind);
        let Some(plan) = plan_of(&object.kind) else {
            return object;
        };
        if let ObjectKind::Stairs {
            style: StairStyle::L,
            turn_after: Some(n),
            ..
        } = &mut object.kind
        {
            *n = (*n).clamp(1, plan.steps - 3);
        }
        let was = self.doc().object(object.id).map(|o| &o.kind);
        let wide = |kind: &ObjectKind| match kind {
            ObjectKind::Stairs { width, .. } => Some(*width),
            _ => None,
        };
        if let Some(was) = was
            && wide(was) != wide(&object.kind)
            && let Some(before) = plan_of(was)
            && beside_walls(&self.view(), &before).is_some_and(|by| by.hypot() < AGAINST)
            && let Some(by) = beside_walls(&self.view(), &plan)
            && let ObjectKind::Stairs { foot, .. } = &mut object.kind
        {
            *foot += by;
        }
        object
    }

    /// Give stairs another shape or turn, keeping their foot and numbers.
    pub fn set_stairs(&mut self, id: ObjectId, to: StairStyle, side: TurnSide, now_ms: i64) {
        let Some(mut object) = self.doc().object(id).cloned() else {
            return;
        };
        let was = object.kind.clone();
        if let ObjectKind::Stairs { style, turn, .. } = &mut object.kind {
            (*style, *turn) = (to, side);
        }
        if object.kind != was {
            let object = self.settled(object);
            self.execute(loma_core::command::Command::Replace { object }, now_ms);
        }
    }
}

#[cfg(test)]
mod tests {
    use kurbo::{BezPath, Rect, Shape as _};
    use loma_core::command::Command;
    use loma_core::geometry::{Point, StairPlan};
    use loma_core::model::{Object, ObjectId, ObjectKind, StairStyle, Storey, StoreyId, TurnSide};
    use loma_core::query::{SnapKind, stairs_of};
    use loma_core::units::UnitSystem;

    use super::*;
    use crate::catalog::{HouseTool, house_tool};
    use crate::handles::HandleKind;
    use crate::inspector::{
        Field, FieldError, apply_field, field_hint, field_value, inspector_fields, measures,
    };
    use crate::part::Part;
    use crate::render::{RenderItem, RenderShape};
    use crate::state::EditorState;
    use crate::strings::EN;
    use crate::test_util::{NO, SHIFT, click, state_with};
    use crate::tools::{Input, Key, Modifiers, ToolKind};

    const ALT: Modifiers = Modifiers { alt: true, ..NO };
    const METRIC: UnitSystem = UnitSystem::Metric;

    fn p(x: f64, y: f64) -> Point {
        Point::new(x, y)
    }

    fn wall(a: (f64, f64), b: (f64, f64)) -> ObjectKind {
        ObjectKind::Wall {
            start: p(a.0, a.1),
            end: p(b.0, b.1),
            thickness: 300.,
            height: 2500.,
        }
    }

    /// A 5 × 4 m house: ground ceiling 2.50 m, and a first floor with a room.
    fn house() -> (EditorState, StoreyId) {
        let mut s = state_with(Vec::new());
        s.set_part(Part::House);
        let up = StoreyId::new();
        let storey = Storey {
            id: up,
            name: String::new(),
            ceiling: 2500.,
        };
        assert!(s.execute(
            Command::SetStoreys {
                ground_ceiling: Some(2500.),
                storeys: vec![storey]
            },
            1
        ));
        for floor in [None, Some(up)] {
            s.set_floor(floor);
            s.set_tool(house_tool(HouseTool::ExteriorWall));
            for q in [(0., 0.), (5000., 0.), (5000., 4000.), (0., 4000.), (0., 0.)] {
                click(&mut s, p(q.0, q.1), ALT);
            }
            s.handle(Input::Key(Key::Enter, NO), 1);
        }
        s.set_tool(house_tool(HouseTool::FillRoom));
        click(&mut s, p(2500., 2000.), ALT);
        s.set_tool(ToolKind::Select);
        s.selection.clear();
        s.set_floor(None);
        (s, up)
    }

    /// Place stairs with a click at (x, y).
    fn place(s: &mut EditorState, x: f64, y: f64, m: Modifiers) -> ObjectId {
        s.set_tool(house_tool(HouseTool::Stairs));
        s.handle(Input::Move(p(x, y), m), 1);
        click(s, p(x, y), m);
        s.selection[0]
    }

    fn get(s: &EditorState, id: ObjectId) -> &Object {
        s.doc().object(id).unwrap()
    }

    fn at(s: &EditorState, id: ObjectId) -> (Point, f64) {
        let ObjectKind::Stairs { foot, rotation, .. } = get(s, id).kind else {
            panic!("not stairs")
        };
        (foot, rotation)
    }

    fn plan(s: &EditorState, id: ObjectId) -> StairPlan {
        stairs_of(s.doc(), get(s, id)).unwrap()
    }

    fn near(a: Point, b: Point) {
        assert!(a.distance(b) < 0.1, "{a:?} is not {b:?}");
    }

    /// Type into a box of the panel.
    fn typed(s: &mut EditorState, id: ObjectId, field: Field, text: &str) {
        let new = apply_field(get(s, id), field, text, METRIC).unwrap();
        s.replace_object(new, 1).unwrap();
    }

    fn drag(s: &mut EditorState, from: Point, to: Point, m: Modifiers) {
        s.handle(Input::Down(from, m), 1);
        s.handle(Input::Move(from.midpoint(to), m), 1);
        s.handle(Input::Move(to, m), 1);
        s.handle(Input::Up(to, m), 1);
    }

    /// The area of the one room upstairs, in m².
    fn upstairs(s: &EditorState) -> f64 {
        let is = |o: &&Object| o.storey.is_some() && matches!(o.kind, ObjectKind::Room { .. });
        let room = s.doc().objects.iter().find(is).unwrap();
        room_area_in(s.doc(), room) / 1e6
    }

    #[test]
    fn a_click_places_stairs() {
        let (mut s, up) = house();
        let before = s.doc().objects.len();
        let id = place(&mut s, 2500., 3700., ALT);
        assert_eq!(at(&s, id), (p(2500., 3700.), 0.));
        assert_eq!(
            (get(&s, id).storey, s.tool().clone()),
            (None, ToolKind::Select)
        );
        assert_eq!(
            (s.selection.as_slice(), get(&s, id).name.as_str()),
            ([id].as_slice(), "Stairs")
        );
        assert!(s.undo(2));
        assert_eq!(s.doc().objects.len(), before);
        s.set_floor(Some(up));
        let id = place(&mut s, 2500., 3700., ALT);
        assert_eq!(get(&s, id).storey, Some(up));
        // Escape while pressing places nothing
        let before = s.doc().objects.len();
        s.set_tool(house_tool(HouseTool::Stairs));
        s.handle(Input::Down(p(2000., 2000.), ALT), 1);
        s.handle(Input::Move(p(3000., 2000.), ALT), 1);
        assert_eq!(s.preview().shapes.len(), 1);
        s.handle(Input::Key(Key::Escape, NO), 1);
        s.handle(Input::Up(p(3000., 2000.), ALT), 1);
        assert_eq!(s.doc().objects.len(), before);
    }

    #[test]
    fn dragging_first_chooses_the_way_up() {
        let (mut s, _) = house();
        for (to, deg) in [
            ((2000., 3000.), 90.),
            ((1000., 3900.), 180.),
            ((1000., 2000.), 0.),
            ((400., 3050.), 270.),
            ((1500., 2150.), 30.),
        ] {
            s.set_tool(house_tool(HouseTool::Stairs));
            drag(&mut s, p(1000., 3000.), p(to.0, to.1), ALT);
            assert_eq!(at(&s, s.selection[0]), (p(1000., 3000.), deg), "{to:?}");
        }
    }

    #[test]
    fn they_sit_flush() {
        let open = |kinds| {
            let mut s = state_with(kinds);
            s.set_part(Part::House);
            s
        };
        // one wall on the left, its face at x = 150
        let mut s = open(vec![wall((0., 0.), (0., 8000.))]);
        let id = place(&mut s, 720., 6000., NO);
        near(at(&s, id).0, p(600., 6000.));
        let id = place(&mut s, 720., 6000., ALT);
        near(at(&s, id).0, p(720., 6000.));
        let id = place(&mut s, 800., 6000., NO);
        near(at(&s, id).0, p(800., 6000.));
        // clicked at the wall itself, they come to stand beside it
        let id = place(&mut s, 200., 6000., NO);
        near(at(&s, id).0, p(600., 6000.));

        // in a corner they touch both walls
        let corner = vec![wall((0., 8000.), (0., 0.)), wall((0., 0.), (8000., 0.))];
        let mut s = open(corner);
        let id = place(&mut s, 720., 3770., NO);
        near(at(&s, id).0, p(600., 3650.));
        // and so when dragged there
        let id = place(&mut s, 3000., 6000., ALT);
        drag(&mut s, p(3000., 5000.), p(730., 2760.), NO);
        near(at(&s, id).0, p(600., 3650.));
        let id = place(&mut s, 3000., 6000., ALT);
        drag(&mut s, p(3000., 5000.), p(730., 2760.), ALT);
        near(at(&s, id).0, p(730., 3760.));

        // 3 degrees out of line
        let lean = 8000. * 3f64.to_radians().tan();
        let mut s = open(vec![wall((0., 0.), (lean, 8000.))]);
        s.snap_grid = false;
        let id = place(&mut s, 870., 6000., NO);
        near(at(&s, id).0, p(870., 6000.));
    }

    #[test]
    fn the_handle_turns_them_about_the_foot() {
        let (mut s, _) = house();
        let id = place(&mut s, 2500., 3700., ALT);
        let handles = s.handles();
        assert_eq!(handles.len(), 1);
        assert_eq!(handles[0].kind, HandleKind::Rotate);
        let grip = handles[0].at;
        assert!(grip.x == 2500. && grip.y < 200.);
        drag(&mut s, grip, p(5900., 3800.), SHIFT);
        assert_eq!(at(&s, id), (p(2500., 3700.), 90.));
        assert!(s.undo(2));
        drag(&mut s, grip, p(2500. + 1000., 3700. - 1000.), NO);
        let (foot, deg) = at(&s, id);
        assert!(foot == p(2500., 3700.) && (deg - 45.).abs() < 0.01, "{deg}");
    }

    #[test]
    fn numbers() {
        use Field::*;
        let (mut s, _) = house();
        let id = place(&mut s, 2500., 3700., ALT);
        assert_eq!(
            inspector_fields(&get(&s, id).kind),
            [Name, Width, Going, Steps, Rotation]
        );
        let shown = |s: &EditorState, f| field_value(get(s, id), f, METRIC);
        assert_eq!(
            [Width, Going, Steps].map(|f| shown(&s, f)),
            ["90 cm", "25 cm", ""]
        );
        assert_eq!(
            field_hint(s.doc(), get(&s, id), Steps).as_deref(),
            Some("15")
        );
        assert_eq!(field_hint(s.doc(), get(&s, id), Width), None);
        typed(&mut s, id, Width, "1 m");
        assert_eq!(shown(&s, Width), "1.00 m");
        typed(&mut s, id, Width, "3 m");
        assert_eq!(shown(&s, Width), "2.00 m");
        typed(&mut s, id, Going, "5 cm");
        assert_eq!(shown(&s, Going), "15 cm");
        typed(&mut s, id, Steps, " 13 ");
        assert_eq!((shown(&s, Steps).as_str(), plan(&s, id).steps), ("13", 13));
        typed(&mut s, id, Steps, "500");
        assert_eq!(plan(&s, id).steps, 40);
        typed(&mut s, id, Steps, "");
        assert_eq!((shown(&s, Steps).as_str(), plan(&s, id).steps), ("", 15));
        for bad in ["abc", "12.5", "-3"] {
            let got = apply_field(get(&s, id), Steps, bad, METRIC);
            assert_eq!(got.unwrap_err(), FieldError::NotACount, "{bad}");
        }
        typed(&mut s, id, Rotation, "-90");
        assert_eq!(at(&s, id).1, 270.);
        s.set_stairs(id, StairStyle::L, TurnSide::Left, 1);
        assert!(inspector_fields(&get(&s, id).kind).contains(&TurnAfter));
        assert_eq!(
            field_hint(s.doc(), get(&s, id), TurnAfter).as_deref(),
            Some("7")
        );
        typed(&mut s, id, TurnAfter, "3");
        assert_eq!(shown(&s, TurnAfter), "3");
        s.set_stairs(id, StairStyle::U, TurnSide::Left, 1);
        assert!(!inspector_fields(&get(&s, id).kind).contains(&TurnAfter));
    }

    #[test]
    fn choosing_a_shape() {
        let (mut s, _) = house();
        let id = place(&mut s, 2500., 3700., ALT);
        let was = get(&s, id).kind.clone();
        s.set_stairs(id, StairStyle::U, TurnSide::Left, 1);
        let ObjectKind::Stairs {
            style,
            turn,
            foot,
            width,
            ..
        } = get(&s, id).kind
        else {
            unreachable!()
        };
        assert_eq!(
            (style, turn, foot, width),
            (StairStyle::U, TurnSide::Left, p(2500., 3700.), 900.)
        );
        let changes = s.change_count();
        s.set_stairs(id, StairStyle::U, TurnSide::Left, 1);
        assert_eq!(s.change_count(), changes, "nothing to do");
        assert!(s.undo(2));
        assert_eq!(get(&s, id).kind, was);
    }

    #[test]
    fn what_the_panel_says() {
        let (mut s, up) = house();
        let id = place(&mut s, 2500., 3700., ALT);
        let says = |s: &EditorState, id| facts(s.doc(), get(s, id));
        assert_eq!(says(&s, id).lines, ["15 steps, each 18.7 cm high"]);
        assert_eq!(says(&s, id).steep, None);
        typed(&mut s, id, Field::Steps, "10");
        let steep = says(&s, id).steep.unwrap();
        assert!(
            steep.contains("22 cm") && steep.ends_with("Check your local rules."),
            "{steep}"
        );
        s.set_floor(Some(up));
        let top = place(&mut s, 2500., 3700., ALT);
        assert_eq!(says(&s, top).lines[1], EN.stairs_no_floor);
        assert_eq!(says(&s, top).lines.len(), 2);
    }

    #[test]
    fn stairs_on_the_highest_floor_say_so() {
        let (mut s, _) = house();
        while s.add_floor(1) {}
        let top = s.doc().storeys.last().unwrap().id;
        s.set_floor(Some(top));
        let id = place(&mut s, 2500., 3700., ALT);
        assert_eq!(facts(s.doc(), get(&s, id)).lines[1], EN.stairs_top_floor);
        // one floor fewer, and there is room for another again
        let mut doc = s.doc().clone();
        doc.storeys.remove(0);
        let stairs = doc.object(id).unwrap();
        assert_eq!(facts(&doc, stairs).lines[1], EN.stairs_no_floor);
    }

    #[test]
    fn the_room_above_gives_way() {
        let (mut s, _) = house();
        let whole = 4.7 * 3.7;
        let is = |v: f64, want: f64| assert!((v - want).abs() < 1e-3, "{v} is not {want}");
        is(upstairs(&s), whole);
        let room = |s: &EditorState| {
            let is = |o: &&Object| o.storey.is_some() && matches!(o.kind, ObjectKind::Room { .. });
            s.doc().objects.iter().find(is).unwrap().clone()
        };
        let before = room(&s);
        let id = place(&mut s, 2500., 3700., ALT);
        is(upstairs(&s), whole - 3.15);
        let shown = &measures(s.doc(), &before, METRIC)[0].1;
        assert!(shown.starts_with("14.2"), "{shown}");
        // half a metre through the bottom wall's face: only what's inside goes
        drag(&mut s, p(2500., 2000.), p(2500., 2150. + 500.), ALT);
        is(upstairs(&s), whole - 3.15 + 0.9 * 0.5);
        assert!(s.undo(2));
        is(upstairs(&s), whole - 3.15);
        s.selection = vec![id];
        s.delete_selection(3);
        is(upstairs(&s), whole);
        assert!(s.undo(4));
        is(upstairs(&s), whole - 3.15);
        assert_eq!(room(&s), before);
    }

    #[test]
    fn a_new_ceiling() {
        let (mut s, _) = house();
        let id = place(&mut s, 2500., 3700., ALT);
        s.set_ceiling(None, "2.8 m", 1).unwrap();
        assert_eq!((plan(&s, id).steps, at(&s, id).0), (17, p(2500., 3700.)));
        assert!(s.undo(2));
        assert_eq!(plan(&s, id).steps, 15);
    }

    #[test]
    fn only_on_their_own_floor() {
        let (mut s, up) = house();
        let id = place(&mut s, 2500., 3700., ALT);
        let kept = get(&s, id).clone();
        s.set_floor(Some(up));
        assert!(s.selection.is_empty());
        click(&mut s, p(2500., 2000.), NO);
        assert!(!s.selection.contains(&id));
        s.handle(Input::DoubleClick(p(2500., 2000.), NO), 1);
        s.selection.clear();
        s.handle(Input::Key(Key::Escape, NO), 1);
        drag(&mut s, p(-2000., -2000.), p(8000., 8000.), NO);
        assert!(!s.selection.is_empty() && !s.selection.contains(&id));
        s.handle(Input::Key(Key::Delete, NO), 1);
        assert_eq!(get(&s, id), &kept);
        (s.snap_grid, s.snap_radius_px) = (false, 5.);
        assert_eq!(s.snap_point(p(2060., 3690.), NO, &[]).kind, SnapKind::None);
        s.set_floor(None);
        let r = s.snap_point(p(2060., 3690.), NO, &[]);
        assert_eq!((r.kind, r.point), (SnapKind::Vertex, p(2050., 3700.)));
    }

    #[test]
    fn copies_and_floors() {
        let (mut s, up) = house();
        let id = place(&mut s, 2500., 3700., ALT);
        s.set_stairs(id, StairStyle::L, TurnSide::Left, 1);
        typed(&mut s, id, Field::Width, "80 cm");
        s.selection = vec![id];
        s.duplicate_selection(1);
        let copy = s.selection[0];
        assert_ne!(copy, id);
        let foot = at(&s, copy).0;
        let mut kind = get(&s, id).kind.clone();
        if let ObjectKind::Stairs { foot: f, .. } = &mut kind {
            *f = foot;
        }
        assert_eq!(get(&s, copy).kind, kind);
        // the floor above goes, the stairs stay
        s.delete_floor(up, 1);
        assert!(s.doc().object(id).is_some());
        assert!(s.undo(2));

        // a floor on top: the opening goes with the stairs' own floor
        s.set_floor(Some(up));
        let mid = place(&mut s, 2500., 3700., ALT);
        assert!(s.add_floor(1));
        let top = s.doc().storeys[1].id;
        assert_eq!(loma_core::query::stairwells(s.doc(), Some(top)).len(), 1);
        s.delete_floor(up, 1);
        assert!(s.doc().object(mid).is_none());
        // now it stands on the ground, over the ground's two
        assert_eq!(loma_core::query::stairwells(s.doc(), Some(top)).len(), 2);
    }

    fn text_of(items: &[RenderItem], class: &str) -> (String, Point, f64) {
        let it = items.iter().find(|i| i.class == class).unwrap();
        let RenderShape::Text { at, text, size } = &it.shape else {
            panic!("{class} is not a text")
        };
        (text.clone(), *at, *size)
    }

    /// The path of the one item of `class` ("" when there is none).
    fn path_of(items: &[RenderItem], class: &str) -> BezPath {
        let found: Vec<_> = items.iter().filter(|i| i.class == class).collect();
        assert!(found.len() < 2, "{} of {class}", found.len());
        match found.first().map(|i| &i.shape) {
            Some(RenderShape::Path { d, .. }) => BezPath::from_svg(d).unwrap(),
            Some(other) => panic!("{other:?}"),
            None => BezPath::new(),
        }
    }

    fn lines(path: &BezPath) -> usize {
        path.segments().count()
    }

    #[test]
    fn stairs_are_drawn_like_a_plan() {
        let (mut s, _) = house();
        let id = place(&mut s, 2500., 3700., ALT);
        let items: Vec<_> = s
            .plan_items(&[id])
            .into_iter()
            .filter(|i| i.id == id)
            .collect();
        let outline = path_of(&items, "stairs");
        assert_eq!(outline.bounding_box(), Rect::new(2050., 200., 2950., 3700.));
        assert!(items[0].fill.is_some() && items[0].selected);
        assert!(items[1..].iter().all(|i| !i.selected));
        // six steps are up to 1.20 m; the seventh is cut through
        let (whole, above) = (
            path_of(&items, "stairs-treads"),
            path_of(&items, "stairs-above"),
        );
        assert_eq!((lines(&whole), lines(&above)), (6, 7));
        assert_eq!(whole.bounding_box().y0, 3700. - 6. * 250.);
        assert_eq!(above.bounding_box().y1, 3700. - 7. * 250.);
        let cut = path_of(&items, "stairs-break").bounding_box();
        assert!(
            cut.y0 >= 1950. - 60. && cut.y1 <= 2200. + 60. && cut.width() >= 900.,
            "{cut:?}"
        );
        // the arrow goes from the word up to the cut
        let arrow = path_of(&items, "stairs-arrow");
        let (word, at, _) = text_of(&items, "stairs-word");
        assert_eq!(word, "Up");
        assert!((at.x - 2500.).abs() < 1. && at.y > 3200. && at.y < 3700.);
        assert!((arrow.bounding_box().y0 - 2200.).abs() < 1.);
        assert!(arrow.bounding_box().y1 < at.y);
        // hidden with their layer
        let mut layer = s.doc().layer(get(&s, id).layer).unwrap().clone();
        layer.visible = false;
        s.update_layer(layer, 1);
        assert!(s.plan_items(&[]).iter().all(|i| i.id != id));
    }

    #[test]
    fn a_u_shows_both_flights() {
        let (mut s, _) = house();
        let id = place(&mut s, 2000., 3700., ALT);
        s.set_stairs(id, StairStyle::U, TurnSide::Right, 1);
        let items: Vec<_> = s
            .plan_items(&[])
            .into_iter()
            .filter(|i| i.id == id)
            .collect();
        // six edges and the inner side of the first flight; then the landing's
        // edge is dashed, and the flight coming back
        let whole = path_of(&items, "stairs-treads").bounding_box();
        assert!(whole.x1 <= 2450. && whole.y0 >= 1950., "{whole:?}");
        let above = path_of(&items, "stairs-above").bounding_box();
        assert!(above.x1 == 3450. && above.y0 == 1950., "{above:?}");
        // upstairs all of it is whole, and the arrow comes round
        let up = s.doc().storeys[0].id;
        s.set_floor(Some(up));
        let items = s.stairs_below();
        let arrow = path_of(&items, "stairs-arrow").bounding_box();
        assert!(
            arrow.width() > 1000. && (arrow.y1 - 3700.).abs() < 1.,
            "{arrow:?}"
        );
    }

    #[test]
    fn from_above_they_go_down() {
        let (mut s, up) = house();
        let id = place(&mut s, 2500., 3700., ALT);
        assert!(s.stairs_below().is_empty());
        s.set_floor(Some(up));
        let items = s.stairs_below();
        assert!(items.iter().all(|i| i.id == id && !i.selected && !i.faded));
        assert_eq!(lines(&path_of(&items, "stairs-treads")), 13);
        assert!(
            items
                .iter()
                .all(|i| !["stairs-above", "stairs-break"].contains(&i.class))
        );
        let (word, at, _) = text_of(&items, "stairs-word");
        assert_eq!(word, "Down");
        assert!(at.y < 800.);
        let arrow = path_of(&items, "stairs-arrow").bounding_box();
        assert!((arrow.y1 - 3700.).abs() < 1. && arrow.y0 > at.y);
        // over the rooms and under the walls
        let all = s.plan_items(&[]);
        let find = |c: &str| all.iter().position(|i| i.class.starts_with(c)).unwrap();
        let last = |c: &str| all.iter().rposition(|i| i.class.starts_with(c)).unwrap();
        assert!(last("room") < find("stairs") && last("stairs") < find("house-wall"));
        // a hidden layer hides them, not the opening
        let mut layer = s.doc().layer(get(&s, id).layer).unwrap().clone();
        layer.visible = false;
        s.update_layer(layer, 1);
        assert!(s.stairs_below().is_empty());
        assert!((upstairs(&s) - (4.7 * 3.7 - 3.15)).abs() < 1e-3);
    }

    #[test]
    fn the_room_is_open_there() {
        let (mut s, up) = house();
        let drawn = |s: &EditorState| {
            let floor = s
                .plan_items(&[])
                .into_iter()
                .find(|i| i.class.starts_with("room "))
                .unwrap();
            let RenderShape::Path { d, .. } = floor.shape else {
                unreachable!()
            };
            BezPath::from_svg(&d).unwrap()
        };
        s.set_floor(Some(up));
        let room = drawn(&s).area().abs();
        s.set_floor(None);
        let id = place(&mut s, 2500., 3700., ALT);
        assert_eq!(drawn(&s).area().abs(), room, "not on their own floor");
        s.set_floor(Some(up));
        assert!((drawn(&s).area().abs() - room + 3.15e6).abs() < 1.);
        let items = s.plan_items(&[]);
        assert_eq!(text_of(&items, "room-area").0, "14.2 m²");
        let well = Rect::new(2050., 200., 2950., 3700.);
        for class in ["room-name", "room-area"] {
            let (text, at, size) = text_of(&items, class);
            let half = crate::plan_labels::text_width(&text, size) / 2.;
            assert!(
                at.x + half < well.x0 || at.x - half > well.x1,
                "{class} at {at:?}"
            );
        }
        // right across: one room, in two parts
        s.set_floor(None);
        typed(&mut s, id, Field::Going, "30 cm");
        drag(&mut s, p(2500., 2000.), p(2500., 2300.), ALT);
        s.set_floor(Some(up));
        let items = s.plan_items(&[]);
        assert_eq!(
            items
                .iter()
                .filter(|i| i.class.starts_with("room "))
                .count(),
            1
        );
        assert_eq!(drawn(&s).subpaths().count(), 2);
        // names of plants keep clear of the room's name where it now is
        let taken = crate::plan_labels::code_labels(
            &s.view(),
            &s.wells(),
            &[],
            false,
            10.,
            Rect::new(0., 0., 1e4, 1e4),
        );
        assert!(taken.is_empty());
    }

    #[test]
    fn the_boxes_show_what_is_used() {
        let (mut s, _) = house();
        let id = place(&mut s, 2500., 3700., ALT);
        s.set_stairs(id, StairStyle::L, TurnSide::Right, 1);
        // 15 steps: 12 of them at most before the turn
        typed(&mut s, id, Field::TurnAfter, "30");
        assert_eq!(field_value(get(&s, id), Field::TurnAfter, METRIC), "12");
        typed(&mut s, id, Field::Steps, "9");
        assert_eq!(field_value(get(&s, id), Field::TurnAfter, METRIC), "6");
        // an L has four steps at least
        s.set_stairs(id, StairStyle::Straight, TurnSide::Right, 1);
        typed(&mut s, id, Field::Steps, "3");
        s.set_stairs(id, StairStyle::L, TurnSide::Right, 1);
        assert_eq!(field_value(get(&s, id), Field::Steps, METRIC), "4");
        assert_eq!(plan(&s, id).steps, 4);
    }

    #[test]
    fn wider_stairs_stay_beside_their_wall() {
        let (mut s, _) = house();
        // the left wall's inner face is at x = 150
        let left = |s: &EditorState, id| {
            let xs = plan(s, id).outline.into_iter().map(|p| p.x);
            xs.fold(f64::MAX, f64::min)
        };
        let id = place(&mut s, 650., 3700., NO);
        assert!((left(&s, id) - 150.).abs() < 1e-6);
        for width in ["100 cm", "70 cm", "120 cm"] {
            typed(&mut s, id, Field::Width, width);
            assert!((left(&s, id) - 150.).abs() < 1e-6, "{width}");
        }
        assert!(s.undo(2));
        assert!((left(&s, id) - 150.).abs() < 1e-6);
        // out in the room they grow both ways
        let id = place(&mut s, 2500., 3700., ALT);
        typed(&mut s, id, Field::Width, "100 cm");
        assert_eq!(at(&s, id).0.x, 2500.);
        // and where they were put on purpose without snapping, too
        let id = place(&mut s, 620., 3700., ALT);
        typed(&mut s, id, Field::Width, "100 cm");
        assert_eq!(at(&s, id).0.x, 620.);
    }

    #[test]
    fn a_rooms_name_keeps_clear_of_its_stairs() {
        let (mut s, _) = house();
        let area = text_of(&s.plan_items(&[]), "room-area").0;
        let id = place(&mut s, 2500., 3700., ALT);
        let covered = |s: &EditorState| {
            let items = s.plan_items(&[]);
            let stairs = path_of(&items, "stairs").bounding_box();
            ["room-name", "room-area"].map(|class| {
                let (text, at, size) = text_of(&items, class);
                let w = crate::plan_labels::text_width(&text, size);
                let b = Rect::from_center_size(at, (w, size)).intersect(stairs);
                b.width() > 0. && b.height() > 0.
            })
        };
        assert_eq!(covered(&s), [false; 2]);
        // they stand on the floor: it is as large as it was
        assert_eq!(text_of(&s.plan_items(&[]), "room-area").0, area);
        s.set_stairs(id, StairStyle::L, TurnSide::Right, 1);
        assert_eq!(covered(&s), [false; 2]);
    }

    #[test]
    fn the_list_counts_stairs() {
        let (mut s, _) = house();
        place(&mut s, 2500., 3700., ALT);
        place(&mut s, 1000., 3700., ALT);
        let u = place(&mut s, 4000., 3700., ALT);
        s.set_stairs(u, StairStyle::U, TurnSide::Right, 1);
        let rows = crate::list::garden_list(s.doc(), 50.);
        let stairs: Vec<_> = rows
            .iter()
            .filter(|r| r.key.starts_with("stairs:"))
            .map(|r| (r.label.as_str(), r.detail.as_str(), r.quantity, r.priceable))
            .collect();
        assert_eq!(
            stairs,
            [
                ("Stairs, straight", "15 steps, 90 cm wide", 2., true),
                ("Stairs, U-shaped", "15 steps, 90 cm wide", 1., true),
            ]
        );
        let ground = 4.7 * 3.7;
        let wood = rows
            .iter()
            .find(|r| r.key == "floor:wood")
            .unwrap()
            .quantity;
        let up = upstairs(&s);
        assert!(
            (wood - ground - up).abs() < 1e-6 && up < ground - 6.3,
            "{wood} {up}"
        );
        let rooms: f64 = rows
            .iter()
            .filter(|r| r.key.starts_with("room:"))
            .map(|r| r.quantity)
            .sum();
        assert!((rooms - wood).abs() < 1e-6);
        assert!(
            crate::list::to_csv(&rows, &Default::default(), UnitSystem::Metric, "")
                .contains("Stairs, straight")
        );
    }
}
