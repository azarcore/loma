//! Stairs in a design: how far they climb, and the openings they leave in the
//! floor above.

use super::floors::floor_below;
use crate::geometry::{Point, Space, StairPlan, stair_plan};
use crate::model::{
    CEILING_MAX, CEILING_MIN, DEFAULT_CEILING, Document, FLOOR_MM, Object, ObjectKind, StoreyId,
};

/// How far it is from `floor` (None: the ground) up to the next one, or to
/// where the next one would be.
pub fn climb(doc: &Document, floor: Option<StoreyId>) -> f64 {
    let ceiling = doc.ceiling(floor);
    if doc.storeys.last().map(|s| s.id) != floor {
        return ceiling + FLOOR_MM;
    }
    let tallest = doc
        .objects
        .iter()
        .filter(|o| o.storey == floor)
        .filter_map(|o| match o.kind {
            ObjectKind::Wall { height, .. } => Some(height),
            _ => None,
        })
        .reduce(f64::max);
    let known = floor.is_some() || doc.ground_ceiling.is_some();
    let top = match tallest {
        Some(t) if known => t.max(ceiling),
        Some(t) => t,
        None if known => ceiling,
        None => DEFAULT_CEILING,
    };
    top.clamp(CEILING_MIN, CEILING_MAX) + FLOOR_MM
}

/// The stairs `object` is, up to the next floor; None for anything else.
pub fn stairs_of(doc: &Document, object: &Object) -> Option<StairPlan> {
    matches!(object.kind, ObjectKind::Stairs { .. })
        .then(|| climb(doc, object.storey))
        .and_then(|climb| stair_plan(&object.kind, climb))
}

/// How finely (mm) a curved room is followed when stairs cut into it.
const CURVE: f64 = 1.0;

/// The openings in `floor`: where the stairs of the floor below come up. Give
/// it the whole design. (Hidden stairs count: the floor is open all the same.)
pub fn stairwells(doc: &Document, floor: Option<StoreyId>) -> Vec<Vec<Point>> {
    let Some(floor) = floor.filter(|f| doc.storey(*f).is_some()) else {
        return Vec::new();
    };
    let below = floor_below(doc, floor);
    doc.objects
        .iter()
        .filter(|o| o.storey == below)
        .filter_map(|o| stairs_of(doc, o))
        .map(|s| s.outline)
        .collect()
}

/// What is left of a room's floor, largest part first, when `wells` open it.
/// None when none of them reaches it (or it isn't a room): it is as it was.
pub fn room_floor(kind: &ObjectKind, wells: &[Vec<Point>]) -> Option<Vec<Space>> {
    let ObjectKind::Room { shape, holes, .. } = kind else {
        return None;
    };
    if wells.is_empty() {
        return None;
    }
    let room = Space {
        outer: shape.flatten(CURVE),
        holes: holes.iter().map(|h| h.flatten(CURVE)).collect(),
    };
    let left = room.without(wells);
    (left != [room]).then_some(left)
}
