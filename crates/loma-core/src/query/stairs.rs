//! Stairs in a design: how far they climb.

use crate::geometry::{StairPlan, stair_plan};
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
