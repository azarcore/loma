//! Small helpers over object kinds used by tools.

use kurbo::{Rect, Vec2};
use loma_core::geometry::{Point, Shape, roof_corners, roof_edge};
use loma_core::model::{Document, Object, ObjectKind};
use loma_core::query::{dimension_line, opening_span, stairs_of};

use crate::strings::{EN, kind_label};

/// A copy of `kind` with every point moved by `d`.
pub fn translate_kind(kind: &ObjectKind, d: Vec2) -> ObjectKind {
    let mut k = kind.clone();
    // a filled room is filled again from where it was filled: that moves too
    if let ObjectKind::Room { seed, holes, .. } = &mut k {
        if let Some(seed) = seed {
            *seed += d;
        }
        for h in holes {
            *h = h.translated(d);
        }
    }
    match &mut k {
        ObjectKind::PlotBoundary { shape }
        | ObjectKind::Area { shape, .. }
        | ObjectKind::Path { shape, .. }
        | ObjectKind::Linear { shape, .. }
        | ObjectKind::Room { shape, .. }
        | ObjectKind::Structure {
            footprint: shape, ..
        } => *shape = shape.translated(d),
        ObjectKind::Plant { position, .. }
        | ObjectKind::Sensor { position, .. }
        | ObjectKind::Label { position, .. }
        | ObjectKind::Furniture {
            center: position, ..
        }
        | ObjectKind::Roof {
            center: position, ..
        }
        | ObjectKind::Stairs { foot: position, .. } => *position += d,
        // an opening lives on its wall: it moves with it
        ObjectKind::Opening { .. } => {}
        ObjectKind::Dimension { from, to, .. }
        | ObjectKind::Wall {
            start: from,
            end: to,
            ..
        } => {
            *from += d;
            *to += d;
        }
    }
    k
}

/// Axis-aligned bounds including stroke widths and plant spread.
pub fn object_bounds(kind: &ObjectKind) -> Rect {
    let around = |p: Point, r: f64| Rect::new(p.x - r, p.y - r, p.x + r, p.y + r);
    match kind {
        ObjectKind::PlotBoundary { shape } | ObjectKind::Area { shape, .. } => shape.bounding_box(),
        ObjectKind::Structure { footprint, .. } => footprint.bounding_box(),
        ObjectKind::Path { shape, width } => shape.bounding_box().inflate(width / 2.0, width / 2.0),
        ObjectKind::Linear {
            shape, thickness, ..
        } => shape
            .bounding_box()
            .inflate(thickness / 2.0, thickness / 2.0),
        ObjectKind::Plant {
            position, spread, ..
        } => around(*position, spread / 2.0),
        ObjectKind::Label { position, size, .. } => around(*position, *size),
        ObjectKind::Sensor { position, .. } => around(*position, loma_core::query::SENSOR_RADIUS),
        ObjectKind::Dimension { from, to, offset } => {
            let (a, b) = dimension_line(*from, *to, *offset);
            Rect::from_points(*from, *to).union_pt(a).union_pt(b)
        }
        ObjectKind::Wall {
            start,
            end,
            thickness,
            ..
        } => Rect::from_points(*start, *end).inflate(thickness / 2.0, thickness / 2.0),
        ObjectKind::Room { shape, .. } => shape.bounding_box(),
        ObjectKind::Furniture { .. } => corners_rect(kind),
        // an opening's bounds need its wall: see `opening_bounds`
        ObjectKind::Opening { .. } => Rect::ZERO,
        // what of it runs on into another piece isn't part of it
        ObjectKind::Roof { .. } => roof_edge(kind)
            .and_then(|c| points_rect(&c))
            .unwrap_or(Rect::ZERO),
        // how long stairs are depends on their floor: see `object_bounds_in`
        ObjectKind::Stairs { foot, .. } => Rect::from_points(*foot, *foot),
    }
}

fn corners_rect(kind: &ObjectKind) -> Rect {
    let c = kind.furniture_corners().unwrap_or_default();
    points_rect(&c).unwrap_or(Rect::ZERO)
}

fn points_rect(points: &[Point]) -> Option<Rect> {
    let first = *points.first()?;
    let start = Rect::from_points(first, first);
    Some(points.iter().fold(start, |r, p| r.union_pt(*p)))
}

/// Bounds of an opening on its wall (`Rect::ZERO` if its wall is gone).
pub fn opening_bounds(doc: &Document, kind: &ObjectKind) -> Rect {
    opening_span(doc, kind).map_or(Rect::ZERO, |s| {
        let h = s.thickness / 2.0;
        let n = Vec2::new(-s.dir.y, s.dir.x) * h;
        Rect::from_points(s.a + n, s.a - n)
            .union_pt(s.b + n)
            .union_pt(s.b - n)
    })
}

/// Bounds of any object, using its wall for an opening and its floor for stairs.
pub fn object_bounds_in(doc: &Document, object: &Object) -> Rect {
    match &object.kind {
        kind @ ObjectKind::Opening { .. } => opening_bounds(doc, kind),
        kind @ ObjectKind::Stairs { .. } => stairs_of(doc, object)
            .and_then(|s| points_rect(&s.outline))
            .unwrap_or_else(|| object_bounds(kind)),
        kind => object_bounds(kind),
    }
}

/// Corner points of an object (what snapping and anchoring use).
pub fn object_vertices(doc: &Document, object: &Object) -> Vec<Point> {
    let kind = &object.kind;
    match kind {
        ObjectKind::PlotBoundary { shape }
        | ObjectKind::Area { shape, .. }
        | ObjectKind::Path { shape, .. }
        | ObjectKind::Linear { shape, .. }
        | ObjectKind::Room { shape, .. }
        | ObjectKind::Structure {
            footprint: shape, ..
        } => shape.vertices(),
        ObjectKind::Plant { position, .. }
        | ObjectKind::Label { position, .. }
        | ObjectKind::Sensor { position, .. } => vec![*position],
        ObjectKind::Dimension { from, to, .. }
        | ObjectKind::Wall {
            start: from,
            end: to,
            ..
        } => vec![*from, *to],
        ObjectKind::Furniture { .. } => kind.furniture_corners().map(Vec::from).unwrap_or_default(),
        ObjectKind::Stairs { .. } => stairs_of(doc, object)
            .map(|s| s.outline)
            .unwrap_or_default(),
        ObjectKind::Roof { .. } => roof_corners(kind).map(Vec::from).unwrap_or_default(),
        ObjectKind::Opening { .. } => Vec::new(),
    }
}

/// The outline of objects that have one (not house walls, plants, labels or dimensions).
pub fn kind_shape(kind: &ObjectKind) -> Option<&Shape> {
    match kind {
        ObjectKind::PlotBoundary { shape }
        | ObjectKind::Area { shape, .. }
        | ObjectKind::Path { shape, .. }
        | ObjectKind::Linear { shape, .. }
        | ObjectKind::Room { shape, .. }
        | ObjectKind::Structure {
            footprint: shape, ..
        } => Some(shape),
        _ => None,
    }
}

/// A copy of `kind` with its outline replaced (unchanged if it has none).
pub fn with_shape(kind: &ObjectKind, new: Shape) -> ObjectKind {
    let mut k = kind.clone();
    match &mut k {
        ObjectKind::PlotBoundary { shape }
        | ObjectKind::Area { shape, .. }
        | ObjectKind::Path { shape, .. }
        | ObjectKind::Linear { shape, .. }
        | ObjectKind::Structure {
            footprint: shape, ..
        } => *shape = new,
        // a room whose outline is edited by hand no longer follows its walls
        ObjectKind::Room {
            shape, holes, seed, ..
        } => {
            *shape = new;
            holes.clear();
            *seed = None;
        }
        _ => {}
    }
    k
}

/// Name given to newly created objects.
pub fn default_name(kind: &ObjectKind) -> &'static str {
    kind_label(&EN, kind)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::all_kinds_sample;

    #[test]
    fn translate_moves_every_kind() {
        for k in all_kinds_sample() {
            let b0 = object_bounds(&k);
            let b1 = object_bounds(&translate_kind(&k, Vec2::new(100., -50.)));
            assert!(
                (b1.x0 - b0.x0 - 100.).abs() < 1e-6 && (b1.y0 - b0.y0 + 50.).abs() < 1e-6,
                "{k:?}"
            );
        }
    }

    #[test]
    fn bounds_include_stroke_width() {
        let k = ObjectKind::Path {
            shape: Shape::polyline(&[Point::ZERO, Point::new(1000., 0.)], false),
            width: 900.,
        };
        assert_eq!(object_bounds(&k), Rect::new(-450., -450., 1450., 450.));
    }
}
