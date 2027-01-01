//! Which properties the inspector shows for an object, and how typed text is applied.

use loma_core::geometry::{
    EdgeEditError, Segment, SegmentKind, Shape, mend_roof, mend_stairs, stair_plan,
};
use loma_core::model::{
    Document, DoorStyle, FloorFinish, Object, ObjectKind, OpeningKind, RoofStyle, StairStyle,
};
use loma_core::query::{climb, floor_view};
use loma_core::units::{UnitSystem, format_area, format_length, parse_length};

use crate::objects::{kind_shape, with_shape};
use crate::strings::{EN, Strings};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Name,
    Width,
    /// Of a house wall, along its centreline.
    Length,
    Thickness,
    Height,
    Spread,
    Text,
    Depth,
    Sill,
    Head,
    /// Degrees, clockwise on the plan.
    Rotation,
    /// How deep a step of stairs is.
    Going,
    Steps,
    /// Steps before the turn of L stairs.
    TurnAfter,
    /// Of a roof, in degrees from level.
    Pitch,
    Overhang,
}

#[derive(Clone, Debug, PartialEq)]
pub enum FieldError {
    Empty,
    NotALength,
    MustBePositive,
    NotStraight,
    NotAnAngle,
    NotACount,
    AngleNotPossible,
    SillAboveHead,
}

impl FieldError {
    pub fn message(&self, s: &Strings) -> &'static str {
        match self {
            FieldError::Empty => s.err_empty,
            FieldError::NotALength => s.err_not_a_length,
            FieldError::MustBePositive => s.err_must_be_positive,
            FieldError::NotStraight => s.err_not_straight,
            FieldError::NotAnAngle => s.err_not_an_angle,
            FieldError::NotACount => s.err_not_a_count,
            FieldError::AngleNotPossible => s.err_angle_not_possible,
            FieldError::SillAboveHead => s.err_sill_above_head,
        }
    }
}

pub fn inspector_fields(kind: &ObjectKind) -> Vec<Field> {
    use Field::*;
    match kind {
        ObjectKind::Path { .. } => vec![Name, Width],
        ObjectKind::Linear { .. } => vec![Name, Thickness, Height],
        ObjectKind::Structure { .. } => vec![Name, Height],
        ObjectKind::Plant { .. } => vec![Name, Spread, Height],
        ObjectKind::Label { .. } => vec![Name, Text],
        ObjectKind::PlotBoundary { .. }
        | ObjectKind::Area { .. }
        | ObjectKind::Dimension { .. } => vec![Name],
        ObjectKind::Wall { .. } => vec![Name, Length, Thickness, Height],
        ObjectKind::Opening {
            kind: OpeningKind::Door { .. },
            ..
        } => vec![Name, Width, Height],
        ObjectKind::Opening {
            kind: OpeningKind::Window { .. },
            ..
        } => vec![Name, Width, Sill, Head],
        ObjectKind::Room { .. } => vec![Name, Height],
        ObjectKind::Sensor { .. } => vec![Name],
        ObjectKind::Furniture { .. } => vec![Name, Width, Depth, Height, Rotation],
        ObjectKind::Stairs {
            style: StairStyle::L,
            ..
        } => vec![Name, Width, Going, Steps, TurnAfter, Rotation],
        ObjectKind::Stairs { .. } => vec![Name, Width, Going, Steps, Rotation],
        // (a flat one has no pitch to show)
        ObjectKind::Roof {
            style: RoofStyle::Flat,
            ..
        } => vec![Name, Overhang, Length, Width, Rotation],
        ObjectKind::Roof { .. } => vec![Name, Pitch, Overhang, Length, Width, Rotation],
    }
}

/// The length a field edits, if it is a length field on this kind.
fn length_slot(kind: &mut ObjectKind, field: Field) -> Option<&mut f64> {
    match (kind, field) {
        (ObjectKind::Path { width, .. }, Field::Width) => Some(width),
        (ObjectKind::Linear { thickness, .. }, Field::Thickness) => Some(thickness),
        (ObjectKind::Linear { height, .. }, Field::Height)
        | (ObjectKind::Structure { height, .. }, Field::Height)
        | (ObjectKind::Plant { height, .. }, Field::Height) => Some(height),
        (ObjectKind::Plant { spread, .. }, Field::Spread) => Some(spread),
        (ObjectKind::Wall { thickness, .. }, Field::Thickness) => Some(thickness),
        (ObjectKind::Wall { height, .. }, Field::Height)
        | (ObjectKind::Room { height, .. }, Field::Height)
        | (ObjectKind::Furniture { height, .. }, Field::Height)
        | (
            ObjectKind::Opening {
                kind: OpeningKind::Door { height, .. },
                ..
            },
            Field::Height,
        ) => Some(height),
        (ObjectKind::Opening { width, .. }, Field::Width)
        | (ObjectKind::Furniture { width, .. }, Field::Width)
        | (ObjectKind::Stairs { width, .. }, Field::Width)
        | (ObjectKind::Roof { width, .. }, Field::Width) => Some(width),
        (ObjectKind::Roof { length, .. }, Field::Length) => Some(length),
        (ObjectKind::Roof { overhang, .. }, Field::Overhang) => Some(overhang),
        (ObjectKind::Stairs { going, .. }, Field::Going) => Some(going),
        (ObjectKind::Furniture { depth, .. }, Field::Depth) => Some(depth),
        (
            ObjectKind::Opening {
                kind: OpeningKind::Window { sill, .. },
                ..
            },
            Field::Sill,
        ) => Some(sill),
        (
            ObjectKind::Opening {
                kind: OpeningKind::Window { head, .. },
                ..
            },
            Field::Head,
        ) => Some(head),
        _ => None,
    }
}

/// Read-only quantities for an object: area of surfaces, length of lines,
/// and how many of a plant the plan contains (label, value).
pub fn measures(doc: &Document, object: &Object, units: UnitSystem) -> Vec<(&'static str, String)> {
    match &object.kind {
        ObjectKind::PlotBoundary { shape } | ObjectKind::Area { shape, .. } => {
            vec![(EN.measure_area, format_area(shape.area(), units))]
        }
        ObjectKind::Structure { footprint, .. } => {
            vec![(EN.measure_area, format_area(footprint.area(), units))]
        }
        ObjectKind::Path { shape, .. } | ObjectKind::Linear { shape, .. } => {
            vec![(EN.measure_length, format_length(shape.length(), units))]
        }
        ObjectKind::Plant { catalog_id, .. } => {
            let count = match catalog_id {
                Some(id) => doc
                    .objects
                    .iter()
                    .filter(|o| matches!(&o.kind, ObjectKind::Plant { catalog_id: Some(c), .. } if c == id))
                    .count(),
                None => 1,
            };
            vec![(EN.measure_in_plan, count.to_string())]
        }
        ObjectKind::Label { .. } | ObjectKind::Dimension { .. } => Vec::new(),
        ObjectKind::Room { .. } => {
            let area = crate::stairs::room_area_in(doc, object);
            vec![(EN.measure_area, format_area(area, units))]
        }
        // a wall's length is a field of its own
        ObjectKind::Wall { .. }
        | ObjectKind::Opening { .. }
        | ObjectKind::Furniture { .. }
        | ObjectKind::Stairs { .. }
        | ObjectKind::Roof { .. }
        | ObjectKind::Sensor { .. } => Vec::new(),
    }
}

/// Current value of a field as display text.
pub fn field_value(object: &Object, field: Field, units: UnitSystem) -> String {
    match (field, &object.kind) {
        (Field::Name, _) => object.name.clone(),
        (Field::Text, ObjectKind::Label { text, .. }) => text.clone(),
        // empty: as many as it takes (see `field_hint`)
        (Field::Steps, ObjectKind::Stairs { steps: n, .. })
        | (Field::TurnAfter, ObjectKind::Stairs { turn_after: n, .. }) => {
            n.map(|n| n.to_string()).unwrap_or_default()
        }
        (
            Field::Rotation,
            ObjectKind::Furniture { rotation, .. }
            | ObjectKind::Stairs { rotation, .. }
            | ObjectKind::Roof { rotation, .. },
        )
        | (
            Field::Pitch,
            ObjectKind::Roof {
                pitch: rotation, ..
            },
        ) => {
            format!("{}°", round1(*rotation))
        }
        (Field::Length, ObjectKind::Wall { start, end, .. }) => {
            format_length(start.distance(*end), units)
        }
        _ => {
            let mut kind = object.kind.clone();
            length_slot(&mut kind, field)
                .map(|v| format_length(*v, units))
                .unwrap_or_default()
        }
    }
}

/// What an empty box stands for: how many steps are worked out.
pub fn field_hint(doc: &Document, object: &Object, field: Field) -> Option<String> {
    let mut kind = object.kind.clone();
    let ObjectKind::Stairs {
        steps, turn_after, ..
    } = &mut kind
    else {
        return None;
    };
    let n = match field {
        Field::Steps => {
            *steps = None;
            stair_plan(&kind, climb(doc, object.storey))?.steps
        }
        Field::TurnAfter => {
            *turn_after = None;
            crate::stairs::half_way(doc, object.storey, &kind)?
        }
        _ => return None,
    };
    Some(n.to_string())
}

/// A copy of `object` with `input` applied to `field`, or why it can't be.
pub fn apply_field(
    object: &Object,
    field: Field,
    input: &str,
    units: UnitSystem,
) -> Result<Object, FieldError> {
    let mut out = object.clone();
    // what's shown is rounded: left as it is, it mustn't become the value
    if input.trim() == field_value(object, field, units) && !input.trim().is_empty() {
        return Ok(out);
    }
    match field {
        Field::Name | Field::Text => {
            let text = input.trim();
            if text.is_empty() {
                return Err(FieldError::Empty);
            }
            match (&mut out.kind, field) {
                (ObjectKind::Label { text: t, .. }, Field::Text) => *t = text.to_string(),
                _ => out.name = text.to_string(),
            }
        }
        Field::Rotation | Field::Pitch => {
            let text = input.trim().trim_end_matches('°').trim();
            let degrees: f64 = text.parse().map_err(|_| FieldError::NotAnAngle)?;
            if !degrees.is_finite() {
                return Err(FieldError::NotAnAngle);
            }
            if let (Field::Pitch, ObjectKind::Roof { pitch, .. }) = (field, &mut out.kind) {
                *pitch = degrees;
                mend_roof(&mut out.kind);
            } else if let ObjectKind::Furniture { rotation, .. }
            | ObjectKind::Stairs { rotation, .. }
            | ObjectKind::Roof { rotation, .. } = &mut out.kind
            {
                let r = loma_core::model::normalize_degrees(degrees);
                *rotation = if (r - 360.0).abs() < 1e-9 { 0.0 } else { r };
            }
        }
        Field::Steps | Field::TurnAfter => {
            let text = input.trim();
            let count = match text {
                "" => None,
                _ => Some(text.parse().map_err(|_| FieldError::NotACount)?),
            };
            if let ObjectKind::Stairs {
                steps, turn_after, ..
            } = &mut out.kind
            {
                *(if field == Field::Steps {
                    steps
                } else {
                    turn_after
                }) = count;
            }
            mend_stairs(&mut out.kind);
        }
        _ => {
            let value = parse_length(input, units).map_err(|_| FieldError::NotALength)?;
            // a roof may end flush with its walls
            if value < 0.0 || value == 0.0 && field != Field::Overhang {
                return Err(FieldError::MustBePositive);
            }
            if let Some(slot) = length_slot(&mut out.kind, field) {
                *slot = value;
            }
            mend_stairs(&mut out.kind);
            mend_roof(&mut out.kind);
            if let (Field::Length, ObjectKind::Wall { start, end, .. }) = (field, &mut out.kind) {
                let v = *end - *start;
                if v.hypot() < 1e-6 {
                    return Err(FieldError::NotStraight);
                }
                *end = *start + v * (value / v.hypot());
            }
            if let ObjectKind::Opening {
                kind: OpeningKind::Window { sill, head },
                ..
            } = out.kind
                && sill >= head
            {
                return Err(FieldError::SillAboveHead);
            }
        }
    }
    Ok(out)
}

/// One edge of an outline as the inspector lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct EdgeRow {
    pub index: usize,
    pub length: String,
    pub kind: SegmentKind,
    /// The corner at the edge's end, e.g. "90°" (None when an edge there is curved,
    /// or after the last edge of an open line).
    pub angle: Option<String>,
}

/// Degrees with at most one decimal, e.g. "90°", "89.5°".
fn format_angle(radians: f64) -> String {
    format_degrees(radians.to_degrees())
}

pub(crate) fn format_degrees(degrees: f64) -> String {
    let text = format!("{:.1}", round1(degrees));
    format!("{}°", text.strip_suffix(".0").unwrap_or(&text))
}

/// Every edge of the object's outline (empty for objects without one).
pub fn edge_rows(object: &Object, units: UnitSystem) -> Vec<EdgeRow> {
    let Some(shape) = kind_shape(&object.kind) else {
        return Vec::new();
    };
    let vertex_count = shape.vertices().len();
    (0..shape.edge_count())
        .map(|i| {
            let kind = match shape.segments.get(i) {
                Some(Segment::Arc { .. }) => SegmentKind::Arc,
                Some(Segment::Cubic { .. }) => SegmentKind::Cubic,
                _ => SegmentKind::Line,
            };
            let corner = if shape.closed {
                (i + 1) % vertex_count
            } else {
                i + 1
            };
            EdgeRow {
                index: i,
                length: format_length(shape.edge_length(i).unwrap_or(0.0), units),
                kind,
                angle: shape.corner_angle(corner).map(format_angle),
            }
        })
        .collect()
}

fn reshape(
    object: &Object,
    edit: impl FnOnce(&Shape) -> Result<Shape, FieldError>,
) -> Result<Object, FieldError> {
    let shape = kind_shape(&object.kind).ok_or(FieldError::NotStraight)?;
    let new = edit(shape)?;
    Ok(Object {
        kind: with_shape(&object.kind, new),
        ..object.clone()
    })
}

/// Make edge `edge` exactly the typed length (moves its end point).
pub fn apply_edge_length(
    object: &Object,
    edge: usize,
    input: &str,
    units: UnitSystem,
) -> Result<Object, FieldError> {
    let value = parse_length(input, units).map_err(|_| FieldError::NotALength)?;
    if value <= 0.0 {
        return Err(FieldError::MustBePositive);
    }
    reshape(object, |s| {
        s.set_edge_length(edge, value).map_err(|e| match e {
            EdgeEditError::NotStraight => FieldError::NotStraight,
            EdgeEditError::InvalidValue => FieldError::MustBePositive,
            EdgeEditError::OutOfRange => FieldError::NotALength,
        })
    })
}

/// Set the corner at `vertex` to the typed angle in degrees ("90", "90°", "89.5").
pub fn apply_corner_angle(
    object: &Object,
    vertex: usize,
    input: &str,
) -> Result<Object, FieldError> {
    let text = input.trim();
    let text = text.strip_suffix('°').unwrap_or(text).trim();
    let degrees: f64 = text.parse().map_err(|_| FieldError::NotAnAngle)?;
    if !degrees.is_finite() || degrees <= 0.0 || degrees >= 360.0 {
        return Err(FieldError::NotAnAngle);
    }
    reshape(object, |s| {
        s.set_corner_angle(vertex, degrees.to_radians())
            .map_err(|e| match e {
                EdgeEditError::NotStraight => FieldError::NotStraight,
                EdgeEditError::InvalidValue | EdgeEditError::OutOfRange => {
                    FieldError::AngleNotPossible
                }
            })
    })
}

/// Make edge `edge` straight, an arc or a curve.
pub fn apply_segment_kind(
    object: &Object,
    edge: usize,
    kind: SegmentKind,
) -> Result<Object, FieldError> {
    reshape(object, |s| {
        s.convert_segment(edge, kind)
            .map_err(|_| FieldError::NotStraight)
    })
}

fn round1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0 + 0.0 // (-0 becomes 0)
}

/// A room with its floor finish changed.
pub fn with_floor(object: &Object, floor: FloorFinish) -> Object {
    let mut out = object.clone();
    if let ObjectKind::Room { floor: f, .. } = &mut out.kind {
        *f = floor;
    }
    out
}

/// A door with its style changed.
pub fn with_door_style(object: &Object, style: DoorStyle) -> Object {
    let mut out = object.clone();
    if let ObjectKind::Opening {
        kind: OpeningKind::Door { style: s, .. },
        ..
    } = &mut out.kind
    {
        *s = style;
    }
    out
}

/// A door hinged at its other end (`side` false) or opening to the other
/// side of its wall (`side` true).
pub fn flipped(object: &Object, side: bool) -> Object {
    let mut out = object.clone();
    if let ObjectKind::Opening {
        kind:
            OpeningKind::Door {
                flip_hinge,
                flip_side,
                ..
            },
        ..
    } = &mut out.kind
    {
        if side {
            *flip_side = !*flip_side;
        } else {
            *flip_hinge = !*flip_hinge;
        }
    }
    out
}

/// True for a room that follows its walls but they no longer enclose it.
pub fn room_open(doc: &Document, object: &Object) -> bool {
    matches!(&object.kind, ObjectKind::Room { seed: Some(p), .. } if crate::rooms::space_at(&floor_view(doc, object.storey), *p).is_none())
}

#[cfg(test)]
mod house_tests {
    use super::*;
    use loma_core::geometry::Point;
    use loma_core::model::LayerId;

    fn obj(kind: ObjectKind) -> Object {
        Object::new("x", kind, LayerId::new())
    }

    fn window() -> Object {
        obj(ObjectKind::Opening {
            on: loma_core::model::WallAnchor {
                wall: loma_core::model::ObjectId::new(),
                at: 1000.,
            },
            width: 1200.,
            kind: OpeningKind::Window {
                sill: 900.,
                head: 2100.,
            },
        })
    }

    fn sofa() -> Object {
        obj(crate::catalog::furniture_def("sofa-3")
            .unwrap()
            .kind_at(Point::ZERO))
    }

    #[test]
    fn leaving_a_field_untouched_changes_nothing() {
        let w = obj(ObjectKind::Wall {
            start: Point::new(0., 0.),
            end: Point::new(4123.4, 0.),
            thickness: 303.7,
            height: 2503.1,
        });
        for units in [UnitSystem::Metric, UnitSystem::Imperial] {
            for f in inspector_fields(&w.kind) {
                let shown = field_value(&w, f, units);
                assert_eq!(
                    apply_field(&w, f, &shown, units).unwrap(),
                    w,
                    "{f:?} {shown}"
                );
            }
        }
    }

    #[test]
    fn a_wall_is_made_exactly_as_long_as_typed_keeping_its_start_and_direction() {
        let w = obj(ObjectKind::Wall {
            start: Point::new(1000., 1000.),
            end: Point::new(1000., 4000.),
            thickness: 300.,
            height: 2500.,
        });
        assert_eq!(field_value(&w, Field::Length, UnitSystem::Metric), "3.00 m");
        let n = apply_field(&w, Field::Length, "4.25 m", UnitSystem::Metric).unwrap();
        assert!(matches!(n.kind, ObjectKind::Wall { start, end, .. }
            if start == Point::new(1000., 1000.) && end.distance(Point::new(1000., 5250.)) < 1e-6));
        assert!(apply_field(&w, Field::Length, "0", UnitSystem::Metric).is_err());
        assert!(apply_field(&w, Field::Length, "long", UnitSystem::Metric).is_err());
    }

    #[test]
    fn house_fields() {
        use Field::*;
        assert_eq!(
            inspector_fields(&window().kind),
            vec![Name, Width, Sill, Head]
        );
        assert_eq!(
            inspector_fields(&sofa().kind),
            vec![Name, Width, Depth, Height, Rotation]
        );
        let w = apply_field(&window(), Sill, "1 m", UnitSystem::Metric).unwrap();
        assert!(
            matches!(w.kind, ObjectKind::Opening { kind: OpeningKind::Window { sill, .. }, .. } if sill == 1000.)
        );
        assert_eq!(
            apply_field(&window(), Sill, "2.2 m", UnitSystem::Metric),
            Err(FieldError::SillAboveHead)
        );
        assert_eq!(
            field_value(&window(), Head, UnitSystem::Metric),
            format_length(2100., UnitSystem::Metric)
        );
        let s = apply_field(&sofa(), Rotation, "-90°", UnitSystem::Metric).unwrap();
        assert!(matches!(s.kind, ObjectKind::Furniture { rotation, .. } if rotation == 270.));
        assert_eq!(field_value(&s, Rotation, UnitSystem::Metric), "270°");
        assert_eq!(
            apply_field(&sofa(), Rotation, "abc", UnitSystem::Metric),
            Err(FieldError::NotAnAngle)
        );
        let s = apply_field(&sofa(), Depth, "1 m", UnitSystem::Metric).unwrap();
        assert!(matches!(s.kind, ObjectKind::Furniture { depth, .. } if depth == 1000.));
    }

    #[test]
    fn door_and_room_choices() {
        let door = obj(ObjectKind::Opening {
            on: loma_core::model::WallAnchor {
                wall: loma_core::model::ObjectId::new(),
                at: 1000.,
            },
            width: 800.,
            kind: OpeningKind::Door {
                style: DoorStyle::Single,
                height: 2100.,
                flip_hinge: false,
                flip_side: false,
            },
        });
        let d = flipped(&flipped(&door, false), true);
        assert!(matches!(
            d.kind,
            ObjectKind::Opening {
                kind: OpeningKind::Door {
                    flip_hinge: true,
                    flip_side: true,
                    ..
                },
                ..
            }
        ));
        let d = with_door_style(&d, DoorStyle::Sliding);
        assert!(matches!(
            d.kind,
            ObjectKind::Opening {
                kind: OpeningKind::Door {
                    style: DoorStyle::Sliding,
                    ..
                },
                ..
            }
        ));
        let room = obj(ObjectKind::Room {
            shape: Shape::rect(Point::ZERO, 1000., 1000.),
            holes: vec![],
            floor: FloorFinish::Wood,
            height: 2500.,
            seed: Some(Point::new(500., 500.)),
        });
        assert!(matches!(
            with_floor(&room, FloorFinish::Tile).kind,
            ObjectKind::Room {
                floor: FloorFinish::Tile,
                ..
            }
        ));
        // no walls around it any more
        assert!(room_open(&Document::new("g", 0), &room));
        let m = measures(&Document::new("g", 0), &room, UnitSystem::Metric);
        assert_eq!(
            m,
            vec![(EN.measure_area, format_area(1_000_000., UnitSystem::Metric))]
        );
    }

    /// A 4 × 3 m room with a 1 × 0.5 m hole in the middle.
    fn holed() -> ObjectKind {
        ObjectKind::Room {
            shape: Shape::rect(Point::ZERO, 4000., 3000.),
            holes: vec![Shape::rect(Point::new(1500., 1250.), 1000., 500.)],
            floor: FloorFinish::Tile,
            height: 2500.,
            seed: Some(Point::new(500., 500.)),
        }
    }

    #[test]
    fn a_rooms_area_leaves_its_holes_out() {
        let m = measures(&Document::new("g", 0), &obj(holed()), UnitSystem::Metric);
        assert_eq!(m, vec![(EN.measure_area, "11.5 m²".to_string())]);
    }

    #[test]
    fn a_rooms_holes_move_with_it_and_go_when_its_outline_is_edited() {
        let d = kurbo::Vec2::new(100., 200.);
        let ObjectKind::Room { holes, .. } = crate::objects::translate_kind(&holed(), d) else {
            unreachable!()
        };
        assert_eq!(holes[0].bounding_box().origin(), Point::new(1600., 1450.));
        let new = Shape::rect(Point::ZERO, 500., 500.);
        assert!(matches!(
            crate::objects::with_shape(&holed(), new),
            ObjectKind::Room { holes, seed: None, .. } if holes.is_empty()
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::strings::EN;
    use crate::test_util::plant_at;
    use loma_core::geometry::{Point, SegmentKind, Shape};
    use loma_core::model::LayerId;

    #[test]
    fn fields_per_kind() {
        assert_eq!(
            inspector_fields(&plant_at(0., 0., 600.)),
            vec![Field::Name, Field::Spread, Field::Height]
        );
        let path = ObjectKind::Path {
            shape: Shape::polyline(&[Point::ZERO], false),
            width: 1.,
        };
        assert_eq!(inspector_fields(&path), vec![Field::Name, Field::Width]);
    }

    #[test]
    fn edits_plant_spread_with_units() {
        let o = Object::new("Lavender", plant_at(0., 0., 600.), LayerId::new());
        assert_eq!(field_value(&o, Field::Spread, UnitSystem::Metric), "60 cm");
        let o2 = apply_field(&o, Field::Spread, "1,2 m", UnitSystem::Metric).unwrap();
        assert!(matches!(o2.kind, ObjectKind::Plant { spread, .. } if spread == 1200.));
    }

    #[test]
    fn rejects_bad_input_and_leaves_object_unchanged() {
        let o = Object::new("Lavender", plant_at(0., 0., 600.), LayerId::new());
        assert_eq!(
            apply_field(&o, Field::Spread, "abc", UnitSystem::Metric),
            Err(FieldError::NotALength)
        );
        assert_eq!(
            apply_field(&o, Field::Spread, "-2 m", UnitSystem::Metric),
            Err(FieldError::NotALength)
        );
        assert_eq!(
            apply_field(&o, Field::Spread, "0", UnitSystem::Metric),
            Err(FieldError::MustBePositive)
        );
        assert_eq!(
            apply_field(&o, Field::Name, "   ", UnitSystem::Metric),
            Err(FieldError::Empty)
        );
        assert!(matches!(o.kind, ObjectKind::Plant { spread, .. } if spread == 600.));
    }

    #[test]
    fn measures_show_area_length_and_plant_count() {
        let d = crate::test_util::doc_with(vec![
            ObjectKind::Area {
                area_type: loma_core::model::AreaType::Bed,
                shape: Shape::rect(Point::ZERO, 4000., 2100.),
            },
            ObjectKind::Path {
                shape: Shape::polyline(&[Point::ZERO, Point::new(3500., 0.)], false),
                width: 900.,
            },
        ]);
        let bed = &d.objects[0];
        assert_eq!(
            measures(&d, bed, UnitSystem::Metric),
            vec![(EN.measure_area, "8.4 m²".to_string())]
        );
        let path = &d.objects[1];
        assert_eq!(
            measures(&d, path, UnitSystem::Metric),
            vec![(EN.measure_length, "3.50 m".to_string())]
        );

        let def = crate::catalog::builtin_plants()
            .into_iter()
            .find(|p| p.id == "salvia")
            .unwrap();
        let mut d2 = d.clone();
        let l = d2.layers[0].id;
        for (i, x) in [0., 600., 1200.].into_iter().enumerate() {
            d2.apply(
                loma_core::command::Command::Insert {
                    object: def.place(Point::new(x, 0.), l),
                    index: 2 + i,
                },
                1,
            )
            .unwrap();
        }
        let salvia = &d2.objects[2];
        assert_eq!(
            measures(&d2, salvia, UnitSystem::Metric),
            vec![(EN.measure_in_plan, "3".to_string())]
        );
    }

    fn rect_bed() -> Object {
        Object::new(
            "Bed",
            ObjectKind::Area {
                area_type: loma_core::model::AreaType::Bed,
                shape: Shape::rect(Point::ZERO, 4000., 3000.),
            },
            LayerId::new(),
        )
    }

    #[test]
    fn edge_rows_show_lengths_and_corners() {
        let rows = edge_rows(&rect_bed(), UnitSystem::Metric);
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[0].length, "4.00 m");
        assert_eq!(rows[1].length, "3.00 m");
        assert_eq!(rows[0].angle.as_deref(), Some("90°"));
        assert_eq!(rows[0].kind, SegmentKind::Line);
        assert!(
            edge_rows(
                &Object::new("P", plant_at(0., 0., 1.), LayerId::new()),
                UnitSystem::Metric
            )
            .is_empty()
        );
    }

    #[test]
    fn open_lines_have_no_corner_after_the_last_edge() {
        let path = Object::new(
            "Path",
            ObjectKind::Path {
                shape: Shape::polyline(
                    &[Point::ZERO, Point::new(1000., 0.), Point::new(1000., 1000.)],
                    false,
                ),
                width: 900.,
            },
            LayerId::new(),
        );
        let rows = edge_rows(&path, UnitSystem::Metric);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].angle.as_deref(), Some("90°"));
        assert_eq!(rows[1].angle, None);
    }

    #[test]
    fn typed_lengths_and_angles_apply_exactly() {
        let o = apply_edge_length(&rect_bed(), 0, "5 m", UnitSystem::Metric).unwrap();
        assert_eq!(edge_rows(&o, UnitSystem::Metric)[0].length, "5.00 m");
        let o = apply_corner_angle(&o, 1, "100°").unwrap();
        assert_eq!(
            edge_rows(&o, UnitSystem::Metric)[0].angle.as_deref(),
            Some("100°")
        );
        let o = apply_corner_angle(&o, 1, " 89.5 ").unwrap();
        assert_eq!(
            edge_rows(&o, UnitSystem::Metric)[0].angle.as_deref(),
            Some("89.5°")
        );
        assert_eq!(
            apply_edge_length(&o, 0, "abc", UnitSystem::Metric),
            Err(FieldError::NotALength)
        );
        assert_eq!(
            apply_edge_length(&o, 0, "0", UnitSystem::Metric),
            Err(FieldError::MustBePositive)
        );
    }

    #[test]
    fn no_angle_is_minus_nothing() {
        for (degrees, text) in [
            (-0.0, "0°"),
            (-0.04, "0°"),
            (-30.0, "-30°"),
            (12.54, "12.5°"),
        ] {
            assert_eq!(format_degrees(degrees), text);
            let roof = ObjectKind::Roof {
                center: Point::ZERO,
                length: 8000.0,
                width: 6000.0,
                rotation: degrees,
                style: loma_core::model::RoofStyle::Gable,
                pitch: 35.0,
                overhang: 300.0,
                covering: loma_core::model::Covering::Tiles,
            };
            let o = Object::new("", roof, loma_core::model::LayerId::new());
            assert_eq!(field_value(&o, Field::Rotation, UnitSystem::Metric), text);
        }
    }

    #[test]
    fn bad_angles_change_nothing() {
        let tri = Object::new(
            "T",
            ObjectKind::Area {
                area_type: loma_core::model::AreaType::Bed,
                shape: Shape::polyline(
                    &[Point::ZERO, Point::new(1000., 0.), Point::new(0., 1000.)],
                    true,
                ),
            },
            LayerId::new(),
        );
        assert_eq!(
            apply_corner_angle(&tri, 1, "abc"),
            Err(FieldError::NotAnAngle)
        );
        assert_eq!(
            apply_corner_angle(&tri, 1, "0"),
            Err(FieldError::NotAnAngle)
        );
        assert_eq!(
            apply_corner_angle(&tri, 1, "360"),
            Err(FieldError::NotAnAngle)
        );
        assert_eq!(
            apply_corner_angle(&tri, 1, "270"),
            Err(FieldError::AngleNotPossible)
        );
        assert_eq!(
            FieldError::AngleNotPossible.message(&EN),
            EN.err_angle_not_possible
        );
    }

    #[test]
    fn curved_edges_report_and_convert() {
        let o = apply_segment_kind(&rect_bed(), 0, SegmentKind::Arc).unwrap();
        let rows = edge_rows(&o, UnitSystem::Metric);
        assert_eq!(rows[0].kind, SegmentKind::Arc);
        assert_eq!(rows[0].angle, None);
        assert_eq!(
            apply_edge_length(&o, 0, "2 m", UnitSystem::Metric),
            Err(FieldError::NotStraight)
        );
        assert_eq!(
            apply_corner_angle(&o, 1, "90"),
            Err(FieldError::NotStraight)
        );
        let back = apply_segment_kind(&o, 0, SegmentKind::Line).unwrap();
        assert_eq!(
            edge_rows(&back, UnitSystem::Metric)[0].kind,
            SegmentKind::Line
        );
    }
}
