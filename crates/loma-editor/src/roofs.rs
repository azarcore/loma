//! Roofs in the editor: laying and changing them, and keeping them on the
//! walls they stand on.

use kurbo::Vec2;
use loma_core::command::Command;
use loma_core::geometry::{Point, ROOF_SIDE_MAX, ROOF_SIDE_MIN, mend_roof, roof_corners};
use loma_core::model::{
    Covering, Document, Object, ObjectId, ObjectKind, RoofStyle, StoreyId, normalize_degrees,
};
use loma_core::units::{format_area, format_length};

use crate::inspector::{Field, FieldError, apply_field, field_value, inspector_fields};
use crate::state::EditorState;
use crate::strings::EN;

/// A side lies on a wall's face when it is this close (mm) and this much in
/// line, for at least this long (mm).
const ON_FACE: f64 = 20.0;
const IN_LINE: f64 = 0.999_847; // cos 1°
const ALONG: f64 = 500.0;

#[derive(Clone, Copy)]
struct Wall {
    id: ObjectId,
    start: Point,
    end: Point,
    thickness: f64,
}

fn walls(doc: &Document, floor: Option<StoreyId>) -> Vec<Wall> {
    (doc.objects.iter())
        .filter(|o| o.storey == floor)
        .filter_map(wall)
        .collect()
}

fn wall(o: &Object) -> Option<Wall> {
    match o.kind {
        ObjectKind::Wall {
            start,
            end,
            thickness,
            ..
        } if start.distance(end) > 1e-6 => Some(Wall {
            id: o.id,
            start,
            end,
            thickness,
        }),
        _ => None,
    }
}

/// One side of a roof piece: its ends and the way out of it.
#[derive(Clone, Copy)]
struct Side {
    a: Point,
    b: Point,
    out: Vec2,
}

fn sides(kind: &ObjectKind) -> Option<[Side; 4]> {
    let c = roof_corners(kind)?;
    Some([0, 1, 2, 3].map(|i| {
        let (a, b) = (c[i], c[(i + 1) % 4]);
        let out = a.midpoint(b) - c[(i + 2) % 4].midpoint(c[(i + 3) % 4]);
        Side {
            a,
            b,
            out: out / out.hypot().max(1e-9),
        }
    }))
}

/// How far the face of `w` that `side` lies on is out from the side, if it
/// lies on one: -1 or 1 says whether the wall is inside it or beyond.
fn on_face(side: &Side, w: &Wall) -> Option<(f64, f64)> {
    let along = (w.end - w.start) / w.start.distance(w.end);
    if along.cross(side.out).abs() < IN_LINE {
        return None;
    }
    let middle = (w.start - side.a).dot(side.out);
    let beyond = if middle < 0.0 { -1.0 } else { 1.0 };
    let face = middle - beyond * w.thickness / 2.0;
    Some((face, beyond))
}

/// How much of `side` a line from `start` to `end` runs along (mm).
fn beside(side: &Side, start: Point, end: Point) -> f64 {
    let (v, len) = (side.b - side.a, side.a.distance(side.b));
    let t = |p: Point| (p - side.a).dot(v) / len.max(1e-9);
    let (s, e) = (t(start), t(end));
    s.max(e).min(len) - s.min(e).max(0.0)
}

/// A wall moved whole: turned by an angle about its start, and where that went.
#[derive(Clone, Copy)]
struct Turn {
    angle: f64,
    from: Point,
    to: Point,
}

impl Turn {
    fn of(was: &Wall, now: &Wall) -> Option<Turn> {
        let (v, w) = (was.end - was.start, now.end - now.start);
        ((v.hypot() - w.hypot()).abs() < 0.01 && was.thickness == now.thickness).then(|| Turn {
            angle: v.cross(w).atan2(v.dot(w)),
            from: was.start,
            to: now.start,
        })
    }

    fn apply(&self, p: Point) -> Point {
        let (s, c) = self.angle.sin_cos();
        let d = p - self.from;
        self.to + Vec2::new(d.x * c - d.y * s, d.x * s + d.y * c)
    }

    fn same(&self, other: &Turn, near: Point) -> bool {
        let far = near + Vec2::new(10_000.0, 0.0);
        self.apply(near).distance(other.apply(near)) < 0.1
            && self.apply(far).distance(other.apply(far)) < 0.1
    }
}

/// A roof piece as its walls take it along.
struct Followed<'a> {
    object: &'a Object,
    sides: [Side; 4],
    /// Which sides lie on a wall.
    held: [bool; 4],
    step: Step,
}

enum Step {
    /// The whole piece went along.
    Whole(ObjectKind),
    /// Each side moved out this far.
    Sides([f64; 4]),
}

impl Followed<'_> {
    fn kind(&self) -> ObjectKind {
        match &self.step {
            Step::Whole(kind) => kind.clone(),
            Step::Sides(moved) => resized(&self.object.kind, &self.sides, *moved),
        }
    }
}

/// What the roofs do when walls change from `before` to `after`: each side
/// lying on the face of a wall moves with it, and a piece whose walls all
/// went the same way goes with them. A side on no wall that meets another
/// piece's stays with that one. Locked pieces, and ones changed themselves,
/// stay as they are.
pub fn follow(before: &Document, after: &Document) -> Vec<Command> {
    if !(after.objects.iter()).any(|o| matches!(o.kind, ObjectKind::Roof { .. }))
        || crate::house::same_walls(before, after)
    {
        return Vec::new();
    }
    let mut pieces = Vec::new();
    for o in &after.objects {
        if !matches!(o.kind, ObjectKind::Roof { .. })
            || o.locked
            || after.layer(o.layer).is_none_or(|l| l.locked)
            || before.object(o.id).is_none_or(|b| b.kind != o.kind)
        {
            continue;
        }
        // a lean-to's high side is held by the wall of the floor above, also
        // where a wall of its own floor stands under that one
        let own = walls(before, o.storey);
        let next = match o.storey {
            None => before.storeys.first(),
            Some(id) => (before.storeys.iter())
                .position(|s| s.id == id)
                .and_then(|i| before.storeys.get(i + 1)),
        };
        let above = next.map_or(Vec::new(), |s| walls(before, Some(s.id)));
        pieces.extend(followed(o, &own, &above, |id| {
            after.object(id).and_then(wall)
        }));
    }
    let moved: Vec<Option<[Side; 4]>> = (pieces.iter())
        .map(|p| sides(&p.kind()).filter(|_| p.kind() != p.object.kind))
        .collect();
    for i in 0..pieces.len() {
        let me = &pieces[i];
        let Step::Sides(mut step) = me.step else {
            continue;
        };
        for k in (0..4).filter(|k| !me.held[*k]) {
            let side = &me.sides[k];
            let with = (pieces.iter().zip(&moved))
                .filter(|(other, _)| other.object.storey == me.object.storey)
                .filter_map(|(other, new)| Some((other, new.as_ref()?)))
                .flat_map(|(other, new)| other.sides.iter().zip(new))
                .find(|(was, _)| meet(side, was));
            if let Some((was, new)) = with
                && new.out.dot(was.out) >= IN_LINE
            {
                step[k] = (new.a - was.a).dot(side.out);
            }
        }
        pieces[i].step = Step::Sides(step);
    }
    (pieces.iter())
        .map(|p| (p, p.kind()))
        .filter(|(p, kind)| *kind != p.object.kind)
        .map(|(p, kind)| Command::Replace {
            object: Object {
                kind,
                ..p.object.clone()
            },
        })
        .collect()
}

/// Do two pieces meet along these sides, from either side of one line?
fn meet(a: &Side, b: &Side) -> bool {
    a.out.dot(b.out) <= -IN_LINE
        && (b.a - a.a).dot(a.out).abs() <= ON_FACE
        && beside(a, b.a, b.b) >= ALONG
}

fn followed<'a>(
    object: &'a Object,
    own: &[Wall],
    above: &[Wall],
    now: impl Fn(ObjectId) -> Option<Wall>,
) -> Option<Followed<'a>> {
    let kind = &object.kind;
    let sides = sides(kind)?;
    // the wall each side lies on, and which of its faces
    let held: [Option<(&Wall, f64)>; 4] = sides.map(|side| {
        let most = |walls: &'_ [Wall], only_beyond: bool| {
            (0..walls.len())
                .filter_map(|i| {
                    let (face, beyond) = on_face(&side, &walls[i])?;
                    let long = beside(&side, walls[i].start, walls[i].end);
                    let held = face.abs() <= ON_FACE && long >= ALONG;
                    (held && (beyond > 0.0 || !only_beyond)).then_some((i, beyond, long))
                })
                // of two sharing the side alike, the one under the roof
                .max_by(|a, b| a.2.total_cmp(&b.2).then(b.1.total_cmp(&a.1)))
        };
        most(above, true)
            .map(|(i, beyond, _)| (&above[i], beyond))
            .or_else(|| most(own, false).map(|(i, beyond, _)| (&own[i], beyond)))
    });
    let center = sides[0].a.midpoint(sides[1].b);
    let done = |step: Step| Followed {
        object,
        sides,
        held: held.map(|h| h.is_some()),
        step,
    };

    // all gone the same way?
    let turns: Vec<(usize, Option<Turn>)> = (held.iter().enumerate())
        .filter_map(|(i, h)| Some((i, Turn::of(h.as_ref()?.0, &now(h.as_ref()?.0.id)?))))
        .collect();
    let whole = turns.len() == held.iter().flatten().count()
        && turns.iter().any(|t| t.0 % 2 == 0)
        && turns.iter().any(|t| t.0 % 2 == 1);
    if let Some((_, Some(first))) = turns.first()
        && whole
        && turns
            .iter()
            .all(|t| t.1.is_some_and(|t| t.same(first, center)))
    {
        let mut out = kind.clone();
        if let ObjectKind::Roof {
            center, rotation, ..
        } = &mut out
        {
            let to = first.apply(*center);
            if to.distance(*center) >= 1e-6 || first.angle.abs() >= 1e-9 {
                *center = to;
                *rotation = normalize_degrees(*rotation + first.angle.to_degrees());
            }
        }
        if out != *kind {
            return Some(done(Step::Whole(out)));
        }
    }

    // else each side by itself
    let moved: [f64; 4] = [0, 1, 2, 3].map(|i| {
        let step = || {
            let (was, beyond) = held[i]?;
            let new = now(was.id)?;
            on_face(&sides[i], &new)?; // turned away: the side stays
            let face =
                |w: &Wall| (w.start - sides[i].a).dot(sides[i].out) - beyond * w.thickness / 2.0;
            Some(face(&new) - face(was))
        };
        step().filter(|d| d.abs() > 1e-6).unwrap_or(0.0)
    });
    Some(done(Step::Sides(moved)))
}

/// `kind` with each side moved out this far.
fn resized(kind: &ObjectKind, sides: &[Side; 4], moved: [f64; 4]) -> ObjectKind {
    let mut out = kind.clone();
    if moved == [0.0; 4] {
        return out;
    }
    let ObjectKind::Roof {
        center,
        length,
        width,
        ..
    } = &mut out
    else {
        return out;
    };
    for (size, i) in [(width, 0), (length, 1)] {
        let (mut a, mut b) = (moved[i], moved[i + 2]);
        let new = *size + a + b;
        let fits = new.clamp(ROOF_SIDE_MIN, ROOF_SIDE_MAX);
        if new != fits {
            // the side that moved most stops short
            let short = fits - new;
            if a.abs() >= b.abs() {
                a += short;
            } else {
                b += short;
            }
        }
        *size = fits;
        *center += sides[i].out * (a / 2.0) + sides[i + 2].out * (b / 2.0);
    }
    out
}

/// The roofs on `floor`.
pub(crate) fn on_floor(
    doc: &Document,
    floor: Option<StoreyId>,
) -> impl Iterator<Item = &Object> + '_ {
    (doc.objects.iter())
        .filter(move |o| o.storey == floor && matches!(o.kind, ObjectKind::Roof { .. }))
}

/// Moving every roof on `from` to `to`, but not onto one that is there.
pub(crate) fn moved_to(
    doc: &Document,
    from: Option<StoreyId>,
    to: Option<StoreyId>,
) -> Vec<Command> {
    let space = |o: &Object| loma_core::geometry::Space {
        outer: roof_corners(&o.kind).map(Vec::from).unwrap_or_default(),
        holes: Vec::new(),
    };
    let there: Vec<_> = on_floor(doc, to).map(space).collect();
    on_floor(doc, from)
        .map(|o| {
            let mine = space(o);
            let covered: f64 = there.iter().map(|t| t.overlap(&mine)).sum();
            if covered >= mine.area() / 2.0 {
                return Command::Delete { id: o.id };
            }
            Command::Replace {
                object: Object {
                    storey: to,
                    ..o.clone()
                },
            }
        })
        .collect()
}

/// A change made to every roof picked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RoofChange {
    Style(RoofStyle),
    Pitch(f64),
    Overhang(f64),
    Covering(Covering),
    /// A quarter turn in the same place.
    TurnRidge,
}

fn changed(mut kind: ObjectKind, change: RoofChange) -> ObjectKind {
    let ObjectKind::Roof {
        length,
        width,
        rotation,
        style,
        pitch,
        overhang,
        covering,
        ..
    } = &mut kind
    else {
        return kind;
    };
    match change {
        RoofChange::Style(to) => {
            // tiles and slate can't lie flat; felt is for flat roofs
            match (*style, to) {
                (_, RoofStyle::Flat) if matches!(covering, Covering::Tiles | Covering::Slate) => {
                    *covering = Covering::Felt;
                }
                (RoofStyle::Flat, RoofStyle::Gable | RoofStyle::Hip | RoofStyle::Slope)
                    if *covering == Covering::Felt =>
                {
                    *covering = Covering::Tiles;
                }
                _ => {}
            }
            *style = to;
        }
        RoofChange::Pitch(to) => *pitch = to,
        RoofChange::Overhang(to) => *overhang = to,
        RoofChange::Covering(to) => {
            if *style != RoofStyle::Flat || matches!(to, Covering::Metal | Covering::Felt) {
                *covering = to;
            }
        }
        RoofChange::TurnRidge => {
            std::mem::swap(length, width);
            *rotation = normalize_degrees(*rotation + 90.0);
        }
    }
    mend_roof(&mut kind);
    kind
}

/// What the panel says about the roofs picked.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RoofFacts {
    /// How high the highest of them is above the ground (mm).
    pub top: f64,
    /// Along the slopes, where nothing lies over them (mm²).
    pub area: f64,
}

pub fn facts(doc: &Document, ids: &[ObjectId]) -> RoofFacts {
    let roofs = loma_core::query::roofs(doc);
    let picked = || roofs.iter().filter(|r| ids.contains(&r.id));
    RoofFacts {
        top: picked().map(|r| r.top).fold(0.0, f64::max),
        area: picked().flat_map(|r| &r.faces).map(|f| f.area).sum(),
    }
}

/// [`facts`] in words.
pub fn fact_lines(doc: &Document, ids: &[ObjectId]) -> [String; 2] {
    let f = facts(doc, ids);
    [
        EN.roof_top
            .replace("{height}", &format_length(f.top, doc.units)),
        EN.roof_area
            .replace("{area}", &format_area(f.area, doc.units)),
    ]
}

impl EditorState {
    /// Make one change to all these roofs, in one undo step.
    pub fn set_roofs(&mut self, ids: &[ObjectId], change: RoofChange, now_ms: i64) {
        let objects = (ids.iter().filter_map(|id| self.doc().object(*id)))
            .map(|o| Object {
                kind: changed(o.kind.clone(), change),
                ..o.clone()
            })
            .collect();
        self.replace_changed(objects, now_ms);
    }

    /// The selected objects, if all are roofs.
    pub fn selected_roofs(&self) -> Option<Vec<&Object>> {
        let all: Vec<_> = (self.selection.iter())
            .filter_map(|id| self.doc().object(*id))
            .collect();
        let roofs = (all.iter()).all(|o| matches!(o.kind, ObjectKind::Roof { .. }));
        (roofs && !all.is_empty()).then_some(all)
    }

    /// The pitch or overhang the selected roofs share ("" when they differ);
    /// None when none has one.
    pub fn shared_roof_value(&self, field: Field) -> Option<String> {
        let units = self.doc().units;
        let mut values = (self.selected_roofs()?.into_iter())
            .filter(|o| inspector_fields(&o.kind).contains(&field))
            .map(|o| field_value(o, field, units));
        let first = values.next()?;
        Some(if values.all(|v| v == first) {
            first
        } else {
            String::new()
        })
    }

    /// Set the pitch or overhang of every selected roof that has one, in one
    /// undo step.
    pub fn edit_roofs(&mut self, field: Field, input: &str, now_ms: i64) -> Result<(), FieldError> {
        let units = self.doc().units;
        let edited = (self.selected_roofs().unwrap_or_default().into_iter())
            .filter(|o| inspector_fields(&o.kind).contains(&field))
            .map(|o| apply_field(o, field, input, units))
            .collect::<Result<Vec<_>, _>>()?;
        self.replace_changed(edited, now_ms);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use loma_core::geometry::Point;
    use loma_core::model::{Layer, LayerId};
    use loma_core::query::roofs;

    use super::*;
    use crate::catalog::{HouseTool, house_tool};
    use crate::part::Part;
    use crate::test_util::{NO, click, state_with};
    use crate::tools::{Input, Key, Modifiers, ToolKind};

    const ALT: Modifiers = Modifiers { alt: true, ..NO };

    fn p(x: f64, y: f64) -> Point {
        Point::new(x, y)
    }

    /// A house with these outer walls (their middle lines), 300 thick.
    fn house(ring: &[(f64, f64)]) -> EditorState {
        let mut s = state_with(Vec::new());
        s.set_part(Part::House);
        walls(&mut s, ring);
        s
    }

    fn walls(s: &mut EditorState, ring: &[(f64, f64)]) {
        s.set_tool(house_tool(HouseTool::ExteriorWall));
        for q in ring.iter().chain(&ring[..1]) {
            click(s, p(q.0, q.1), ALT);
        }
        s.handle(Input::Key(Key::Enter, NO), 1);
        s.set_tool(ToolKind::Select);
        s.selection.clear();
    }

    /// Outer faces from (-150, -150) to (8150, 6150).
    const PLAIN: [(f64, f64); 4] = [(0., 0.), (8000., 0.), (8000., 6000.), (0., 6000.)];

    fn piece(x0: f64, y0: f64, x1: f64, y1: f64, rotation: f64) -> ObjectKind {
        let (w, h) = (x1 - x0, y1 - y0);
        let (length, width) = if rotation % 180. == 0. {
            (w, h)
        } else {
            (h, w)
        };
        ObjectKind::Roof {
            center: p((x0 + x1) / 2., (y0 + y1) / 2.),
            length,
            width,
            rotation,
            style: RoofStyle::Gable,
            pitch: 35.,
            overhang: 300.,
            covering: Covering::Tiles,
        }
    }

    fn add(s: &mut EditorState, floor: Option<StoreyId>, kind: ObjectKind) -> ObjectId {
        let mut object = Object::new("Roof", kind, s.active_layer_id());
        object.storey = floor;
        let (id, index) = (object.id, s.doc().objects.len());
        // what is added goes on the floor on screen
        let shown = s.floor();
        s.set_floor(floor);
        assert!(s.execute(Command::Insert { object, index }, 1));
        s.set_floor(shown);
        id
    }

    /// Its corners: left, top, right, bottom.
    fn bounds(s: &EditorState, id: ObjectId) -> [f64; 4] {
        let c = roof_corners(&s.doc().object(id).unwrap().kind).unwrap();
        let of =
            |f: fn(f64, f64) -> f64, v: fn(&Point) -> f64| c[1..].iter().map(v).fold(v(&c[0]), f);
        [
            of(f64::min, |p| p.x),
            of(f64::min, |p| p.y),
            of(f64::max, |p| p.x),
            of(f64::max, |p| p.y),
        ]
        .map(|v| (v * 1000.).round() / 1000.)
    }

    fn drag(s: &mut EditorState, from: Point, to: Point) {
        s.handle(Input::Down(from, ALT), 1);
        s.handle(Input::Move(from.midpoint(to), ALT), 1);
        s.handle(Input::Move(to, ALT), 1);
        s.handle(Input::Up(to, ALT), 1);
        s.selection.clear();
    }

    /// Change the wall through `at`.
    fn wall_at(
        s: &mut EditorState,
        at: Point,
        f: impl Fn(&mut Point, &mut Point, &mut f64, &mut f64),
    ) {
        let id = s.doc().objects.iter().find_map(|o| match o.kind {
            ObjectKind::Wall { start, end, .. } if start.midpoint(end).distance(at) < 1. => {
                Some(o.id)
            }
            _ => None,
        });
        let mut object = s.doc().object(id.unwrap()).unwrap().clone();
        if let ObjectKind::Wall {
            start,
            end,
            thickness,
            height,
        } = &mut object.kind
        {
            f(start, end, thickness, height);
        }
        assert!(s.execute(Command::Replace { object }, 1));
    }

    #[test]
    fn an_outer_wall_moves() {
        let mut s = house(&PLAIN);
        let id = add(&mut s, None, piece(-150., -150., 8150., 6150., 0.));
        drag(&mut s, p(8000., 3000.), p(9000., 3000.));
        assert_eq!(bounds(&s, id), [-150., -150., 9150., 6150.]);
        drag(&mut s, p(4000., 0.), p(4000., 500.));
        assert_eq!(bounds(&s, id), [-150., 350., 9150., 6150.]);
        assert!(s.undo(1));
        assert!(s.undo(1));
        assert_eq!(bounds(&s, id), [-150., -150., 8150., 6150.]);
        assert!(
            s.doc()
                .objects
                .iter()
                .any(|o| matches!(o.kind, ObjectKind::Wall { start, .. } if start == p(8000., 0.)))
        );
    }

    #[test]
    fn a_wing_wall_moves() {
        // the wing hangs below the left half of the house
        let ring = [
            (0., 0.),
            (8000., 0.),
            (8000., 6000.),
            (3000., 6000.),
            (3000., 9000.),
            (0., 9000.),
        ];
        let mut s = house(&ring);
        let main = add(&mut s, None, piece(-150., -150., 8150., 6150., 0.));
        let wing = add(&mut s, None, piece(-150., 6150., 3150., 9150., 90.));
        drag(&mut s, p(1500., 9000.), p(1500., 10_000.));
        assert_eq!(bounds(&s, wing), [-150., 6150., 3150., 10_150.]);
        assert_eq!(bounds(&s, main), [-150., -150., 8150., 6150.]);
        // the wall they share moves both
        drag(&mut s, p(5500., 6000.), p(5500., 5500.));
        assert_eq!(bounds(&s, main), [-150., -150., 8150., 5650.]);
        assert_eq!(bounds(&s, wing), [-150., 5650., 3150., 10_150.]);
        drag(&mut s, p(5500., 5500.), p(5500., 7000.));
        assert_eq!(bounds(&s, main), [-150., -150., 8150., 7150.]);
        assert_eq!(bounds(&s, wing), [-150., 7150., 3150., 10_150.]);
        assert!(s.undo(1));
        assert!(s.undo(1));
        assert_eq!(bounds(&s, main), [-150., -150., 8150., 6150.]);
        assert_eq!(bounds(&s, wing), [-150., 6150., 3150., 10_150.]);
    }

    /// A house of two floors with a part of one floor below it on the plan.
    fn with_lean_to() -> (EditorState, ObjectId) {
        let mut s = house(&PLAIN);
        assert!(s.add_floor(1));
        s.set_floor(None);
        s.set_tool(house_tool(HouseTool::ExteriorWall));
        for q in [(8000., 6000.), (8000., 9000.), (0., 9000.), (0., 6000.)] {
            click(&mut s, p(q.0, q.1), ALT);
        }
        s.handle(Input::Key(Key::Enter, NO), 1);
        s.set_tool(ToolKind::Select);
        s.selection.clear();
        let id = add(&mut s, None, piece(-150., 6150., 8150., 9150., 0.));
        (s, id)
    }

    #[test]
    fn a_lean_to_stays_against_the_wall_above() {
        for y in [4000., 7000.] {
            let (mut s, id) = with_lean_to();
            drag(&mut s, p(4000., 6000.), p(4000., y));
            assert_eq!(bounds(&s, id), [-150., 6150., 8150., 9150.], "{y}");
        }
        for y in [5000., 7000.] {
            let (mut s, id) = with_lean_to();
            let up = s.doc().storeys[0].id;
            s.set_floor(Some(up));
            drag(&mut s, p(4000., 6000.), p(4000., y));
            assert_eq!(bounds(&s, id), [-150., y + 150., 8150., 9150.], "{y}");
        }
    }

    #[test]
    fn nothing_snaps_to_a_roof() {
        let mut s = house(&PLAIN);
        add(&mut s, None, piece(-150., -150., 8150., 6150., 0.));
        for floor in [Part::House, Part::Garden] {
            s.set_part(floor);
            let view = s.snap_view();
            assert!(!(view.objects.iter()).any(|o| matches!(o.kind, ObjectKind::Roof { .. })));
        }
    }

    #[test]
    fn a_thicker_wall() {
        let mut s = house(&PLAIN);
        let id = add(&mut s, None, piece(-150., -150., 8150., 6150., 0.));
        wall_at(&mut s, p(8000., 3000.), |_, _, t, _| *t = 500.);
        assert_eq!(bounds(&s, id), [-150., -150., 8250., 6150.]);
    }

    fn replace_walls(s: &mut EditorState, f: impl Fn(Point) -> Point) {
        let commands = (s.doc().objects.iter())
            .filter_map(|o| {
                let mut object = o.clone();
                let ObjectKind::Wall { start, end, .. } = &mut object.kind else {
                    return None;
                };
                (*start, *end) = (f(*start), f(*end));
                Some(Command::Replace { object })
            })
            .collect();
        assert!(s.execute(Command::Batch { commands }, 1));
    }

    #[test]
    fn the_whole_house_moves() {
        let ring = [
            (0., 0.),
            (8000., 0.),
            (8000., 6000.),
            (3000., 6000.),
            (3000., 9000.),
            (0., 9000.),
        ];
        let mut s = house(&ring);
        let main = add(&mut s, None, piece(-150., -150., 8150., 6150., 0.));
        let wing = add(&mut s, None, piece(-150., 6150., 3150., 9150., 90.));
        replace_walls(&mut s, |p| p + Vec2::new(700., -300.));
        assert_eq!(bounds(&s, main), [550., -450., 8850., 5850.]);
        assert_eq!(bounds(&s, wing), [550., 5850., 3850., 8850.]);
    }

    #[test]
    fn the_whole_house_turns() {
        let mut s = house(&PLAIN);
        let id = add(&mut s, None, piece(-150., -150., 8150., 6150., 0.));
        let (sn, c) = 30f64.to_radians().sin_cos();
        replace_walls(&mut s, |p| {
            Point::new(p.x * c - p.y * sn, p.x * sn + p.y * c)
        });
        let ObjectKind::Roof {
            center,
            length,
            width,
            rotation,
            ..
        } = s.doc().object(id).unwrap().kind
        else {
            panic!()
        };
        assert!(center.distance(Point::new(4000. * c - 3000. * sn, 4000. * sn + 3000. * c)) < 1e-6);
        assert!((rotation - 30.).abs() < 1e-9);
        assert_eq!((length, width), (8300., 6300.));
    }

    #[test]
    fn what_was_sized_by_hand_stays() {
        let mut s = house(&PLAIN);
        let id = add(&mut s, None, piece(-500., -500., 8500., 6500., 0.));
        drag(&mut s, p(8000., 3000.), p(9000., 3000.));
        assert_eq!(bounds(&s, id), [-500., -500., 8500., 6500.]);
    }

    #[test]
    fn a_deleted_or_turned_wall_leaves_the_roof() {
        let mut s = house(&PLAIN);
        let id = add(&mut s, None, piece(-150., -150., 8150., 6150., 0.));
        wall_at(&mut s, p(8000., 3000.), |_, end, _, _| end.x += 2000.);
        assert_eq!(bounds(&s, id), [-150., -150., 8150., 6150.]);
        s.selection = (s.doc().objects.iter())
            .map(|o| o.id)
            .filter(|o| *o != id)
            .collect();
        s.delete_selection(1);
        assert_eq!(s.doc().objects.len(), 1);
        assert_eq!(bounds(&s, id), [-150., -150., 8150., 6150.]);
    }

    #[test]
    fn locked_stays() {
        for layer_too in [false, true] {
            let mut s = house(&PLAIN);
            let id = add(&mut s, None, piece(-150., -150., 8150., 6150., 0.));
            let mut object = s.doc().object(id).unwrap().clone();
            if layer_too {
                let layer = Layer {
                    id: LayerId::new(),
                    name: "Roof".into(),
                    visible: true,
                    locked: true,
                };
                object.layer = layer.id;
                assert!(s.execute(Command::UpsertLayer { layer }, 1));
            } else {
                object.locked = true;
            }
            assert!(s.execute(Command::Replace { object }, 1));
            drag(&mut s, p(8000., 3000.), p(9000., 3000.));
            assert_eq!(bounds(&s, id), [-150., -150., 8150., 6150.]);
        }
    }

    #[test]
    fn never_too_small() {
        let mut s = house(&PLAIN);
        let id = add(&mut s, None, piece(-150., -150., 8150., 6150., 0.));
        wall_at(&mut s, p(8000., 3000.), |a, b, _, _| {
            (a.x, b.x) = (100., 100.)
        });
        assert_eq!(bounds(&s, id), [-150., -150., 350., 6150.]);
    }

    #[test]
    fn taller_walls_lift_it() {
        let mut s = house(&PLAIN);
        let id = add(&mut s, None, piece(-150., -150., 8150., 6150., 0.));
        let was = s.doc().object(id).unwrap().clone();
        wall_at(&mut s, p(8000., 3000.), |_, _, _, h| *h = 3100.);
        assert_eq!(s.doc().object(id).unwrap(), &was);
        assert_eq!(roofs(s.doc())[0].base, 3100.);
    }

    #[test]
    fn add_floor_takes_the_roof_up() {
        let mut s = house(&PLAIN);
        let id = add(&mut s, None, piece(-150., -150., 8150., 6150., 0.));
        assert!(s.add_floor(1));
        let up = s.floor();
        assert!(up.is_some());
        assert_eq!(s.doc().object(id).unwrap().storey, up);
        // a lean-to on the ground stays there when another floor comes
        let low = add(&mut s, None, piece(-150., 6150., 8150., 9000., 0.));
        assert!(s.add_floor(1));
        assert_eq!(s.doc().object(id).unwrap().storey, s.floor());
        assert_eq!(s.doc().object(low).unwrap().storey, None);
        assert!(s.undo(1));
        assert_eq!(s.doc().object(id).unwrap().storey, up);
        assert!((roofs(s.doc())[0].base - 5300.).abs() < 1e-6);
    }

    #[test]
    fn delete_top_floor_brings_it_down() {
        let mut s = house(&PLAIN);
        let id = add(&mut s, None, piece(-150., -150., 8150., 6150., 0.));
        assert!(s.add_floor(1));
        let first = s.floor().unwrap();
        assert!(s.add_floor(1));
        let top = s.floor().unwrap();
        s.delete_floor(top, 1);
        assert_eq!(s.doc().object(id).unwrap().storey, Some(first));
        // one below already covers the same place
        let low = add(&mut s, None, piece(-150., -150., 8150., 6000., 0.));
        s.delete_floor(first, 1);
        assert!(s.doc().object(id).is_none());
        assert_eq!(s.doc().object(low).unwrap().storey, None);
        assert!(s.undo(1));
        assert_eq!(s.doc().object(id).unwrap().storey, Some(first));
    }

    #[test]
    fn delete_middle_floor() {
        let mut s = house(&PLAIN);
        let id = add(&mut s, None, piece(-150., -150., 8150., 6150., 0.));
        assert!(s.add_floor(1));
        let first = s.floor().unwrap();
        assert!(s.add_floor(1));
        let top = s.floor();
        let low = add(&mut s, Some(first), piece(8150., 0., 9000., 3000., 0.));
        s.delete_floor(first, 1);
        assert!(s.doc().object(low).is_none());
        assert_eq!(s.doc().object(id).unwrap().storey, top);
    }

    #[test]
    fn a_change_of_walls_is_quick() {
        // three floors of 100 walls, and 20 pieces of roof
        let mut s = state_with(Vec::new());
        s.set_part(Part::House);
        let storeys: Vec<_> = (0..2)
            .map(|_| loma_core::model::Storey {
                id: StoreyId::new(),
                name: String::new(),
                ceiling: 2500.,
            })
            .collect();
        let floors = [None, Some(storeys[0].id), Some(storeys[1].id)];
        let mut commands = vec![Command::SetStoreys {
            ground_ceiling: Some(2500.),
            storeys,
        }];
        let layer = s.active_layer_id();
        let mut put = |kind, storey| {
            let object = Object {
                storey,
                ..Object::new("", kind, layer)
            };
            let index = commands.len() - 1;
            commands.push(Command::Insert { object, index });
        };
        for floor in floors {
            for i in 0..25 {
                let (x, y) = (f64::from(i % 5) * 9000., f64::from(i / 5) * 7000.);
                for k in 0..4 {
                    let (a, b) = (PLAIN[k], PLAIN[(k + 1) % 4]);
                    let kind = ObjectKind::Wall {
                        start: p(a.0 + x, a.1 + y),
                        end: p(b.0 + x, b.1 + y),
                        thickness: 300.,
                        height: 2500.,
                    };
                    put(kind, floor);
                }
            }
        }
        for i in 0..20 {
            let (x, y) = (f64::from(i % 5) * 9000., f64::from(i / 5) * 7000.);
            put(
                piece(x - 150., y - 150., x + 8150., y + 6150., 0.),
                floors[2],
            );
        }
        assert!(s.execute(Command::Batch { commands }, 1));
        let before = s.doc().clone();
        let mut after = before.clone();
        for o in &mut after.objects {
            if let ObjectKind::Wall { start, end, .. } = &mut o.kind {
                start.x += 10.;
                end.x += 10.;
            }
        }
        let t = std::time::Instant::now();
        let made = follow(&before, &after);
        let drawn = roofs(&after).len();
        let took = t.elapsed();
        assert_eq!((made.len(), drawn), (20, 20));
        println!("{took:?}");
        let limit = if cfg!(debug_assertions) { 200 } else { 10 };
        assert!(took.as_millis() < limit, "{took:?}");
    }
}
