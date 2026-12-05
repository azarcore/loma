//! Where a door or window sits on its wall.

use kurbo::Vec2;

use crate::geometry::Point;
use crate::model::{Document, ObjectKind};

/// An opening's place on its wall: `a`..`b` on the wall's centreline, the
/// unit direction `dir` from `a` to `b`, and the wall's thickness and height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OpeningSpan {
    pub a: Point,
    pub b: Point,
    pub dir: Vec2,
    pub thickness: f64,
    pub wall_height: f64,
}

/// The span of an `Opening` (clamped inside its segment), or None if its wall
/// or segment is missing or the segment is shorter than the opening.
pub fn opening_span(doc: &Document, opening: &ObjectKind) -> Option<OpeningSpan> {
    let ObjectKind::Opening {
        wall,
        segment,
        at,
        width,
        ..
    } = opening
    else {
        return None;
    };
    let ObjectKind::Wall {
        shape,
        thickness,
        height,
    } = &doc.objects.iter().find(|o| o.id == *wall)?.kind
    else {
        return None;
    };
    let (s, e) = shape.edge_ends(*segment)?;
    let len = s.distance(e);
    let at = clamp_at(len, *at, *width)?;
    let dir = (e - s) / len;
    Some(OpeningSpan {
        a: s + dir * (at - width / 2.0),
        b: s + dir * (at + width / 2.0),
        dir,
        thickness: *thickness,
        wall_height: *height,
    })
}

/// `at` moved so an opening of `width` fits inside a segment of `len`, or
/// None when it can't fit.
pub fn clamp_at(len: f64, at: f64, width: f64) -> Option<f64> {
    if width.is_nan() || width <= 0.0 || width > len + 1e-6 {
        return None;
    }
    Some(at.clamp(width / 2.0, (len - width / 2.0).max(width / 2.0)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamp_at_keeps_openings_on_their_segment() {
        assert_eq!(clamp_at(3000., 2900., 800.), Some(2600.));
        assert_eq!(clamp_at(3000., 100., 800.), Some(400.));
        assert_eq!(clamp_at(3000., 1500., 800.), Some(1500.));
        assert_eq!(clamp_at(600., 300., 800.), None);
        assert_eq!(clamp_at(800., 0., 800.), Some(400.));
    }
}
