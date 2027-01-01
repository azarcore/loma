//! House walls in a document: their outlines, and where things sit on them.

use std::collections::HashMap;

use kurbo::Vec2;

use crate::geometry::{Point, Space, WallLine, WallOutline, spaces, wall_outlines};
use crate::model::{Document, Object, ObjectId, ObjectKind, StoreyId};

/// Every house wall, as the joins see it. Give it one floor (`floor_view`):
/// walls on different floors never meet.
pub fn wall_lines(doc: &Document) -> Vec<WallLine> {
    lines_where(doc, |_| true)
}

/// The walls of `floor` with how high each is.
pub(super) fn wall_lines_on(doc: &Document, floor: Option<StoreyId>) -> Vec<(WallLine, f64)> {
    let on = |o: &Object| o.storey == floor && matches!(o.kind, ObjectKind::Wall { .. });
    let heights = doc.objects.iter().filter(|o| on(o)).map(|o| match o.kind {
        ObjectKind::Wall { height, .. } => height,
        _ => 0.0,
    });
    lines_where(doc, on).into_iter().zip(heights).collect()
}

fn lines_where(doc: &Document, keep: impl Fn(&Object) -> bool) -> Vec<WallLine> {
    doc.objects
        .iter()
        .filter(|o| keep(o))
        .filter_map(|o| match o.kind {
            ObjectKind::Wall {
                start,
                end,
                thickness,
                ..
            } => Some(WallLine {
                id: o.id,
                start,
                end,
                thickness,
            }),
            _ => None,
        })
        .collect()
}

/// The outline of every house wall, by its id. (Walls on hidden layers count
/// too, so hiding a layer never reshapes the others.) Each floor's walls join
/// on their own.
pub fn house_outlines(doc: &Document) -> HashMap<ObjectId, WallOutline> {
    let floors = std::iter::once(None).chain(doc.storeys.iter().map(|s| Some(s.id)));
    floors
        .flat_map(|floor| wall_outlines(&lines_where(doc, |o| o.storey == floor)))
        .map(|o| (o.id, o))
        .collect()
}

/// The spaces the house walls close off, largest first. Give it one floor.
pub fn house_spaces(doc: &Document) -> Vec<Space> {
    spaces(&wall_outlines(&wall_lines(doc)))
}

/// A wall as something to place things along.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WallFrame {
    pub start: Point,
    /// From its start to its end, one unit long.
    pub dir: Vec2,
    pub len: f64,
    pub thickness: f64,
    pub height: f64,
}

/// The frame of house wall `id`; None if there's no such wall or it has no
/// length.
pub fn wall_frame(doc: &Document, id: ObjectId) -> Option<WallFrame> {
    let ObjectKind::Wall {
        start,
        end,
        thickness,
        height,
    } = doc.object(id)?.kind
    else {
        return None;
    };
    let len = start.distance(end);
    (len > 1e-6).then(|| WallFrame {
        start,
        dir: (end - start) / len,
        len,
        thickness,
        height,
    })
}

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

/// The span of an `Opening` (clamped inside its wall), or None if its wall is
/// missing or shorter than the opening.
pub fn opening_span(doc: &Document, opening: &ObjectKind) -> Option<OpeningSpan> {
    let ObjectKind::Opening { on, width, .. } = opening else {
        return None;
    };
    let w = wall_frame(doc, on.wall)?;
    let at = clamp_at(w.len, on.at, *width)?;
    Some(OpeningSpan {
        a: w.start + w.dir * (at - width / 2.0),
        b: w.start + w.dir * (at + width / 2.0),
        dir: w.dir,
        thickness: w.thickness,
        wall_height: w.height,
    })
}

/// `at` moved so an opening of `width` fits inside a wall of `len`, or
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
    fn clamp_at_keeps_openings_on_their_wall() {
        assert_eq!(clamp_at(3000., 2900., 800.), Some(2600.));
        assert_eq!(clamp_at(3000., 100., 800.), Some(400.));
        assert_eq!(clamp_at(3000., 1500., 800.), Some(1500.));
        assert_eq!(clamp_at(600., 300., 800.), None);
        assert_eq!(clamp_at(800., 0., 800.), Some(400.));
    }
}
