//! A house floor by floor. What works on one floor (drawing, picking,
//! snapping, joining walls, finding rooms) gets a design cut down to it, so it
//! can't touch the others by mistake.

use std::borrow::Cow;

use kurbo::Vec2;

use super::wall_lines;
use crate::geometry::{Point, Space, WallOutline, spaces, wall_outlines};
use crate::model::{Document, Object, ObjectId, ObjectKind, StoreyId};

/// How far apart (mm) a wall's sides are looked at, and how far out.
const LOOK_EVERY: f64 = 100.0;
/// The most places looked at along one wall, however long it is.
const LOOKS_MAX: f64 = 2000.0;
const LOOK_OUT: f64 = 1.0;

/// `doc` with only the objects `keep` wants, for looking at: without care,
/// the job log, products and what was deleted.
fn cut(doc: &Document, keep: impl Fn(&Object) -> bool) -> Document {
    Document {
        schema_version: doc.schema_version,
        id: doc.id,
        name: doc.name.clone(),
        created: doc.created,
        modified: doc.modified,
        units: doc.units,
        layers: doc.layers.clone(),
        storeys: doc.storeys.clone(),
        ground_ceiling: doc.ground_ceiling,
        objects: doc.objects.iter().filter(|o| keep(o)).cloned().collect(),
        tombstones: Vec::new(),
        background: doc.background.clone(),
        custom_plants: doc.custom_plants.clone(),
        prices: doc.prices.clone(),
        currency: doc.currency.clone(),
        gravel_depth: doc.gravel_depth,
        care: Default::default(),
        log: Vec::new(),
        products: Vec::new(),
        tasks: Vec::new(),
        north: doc.north,
        location: doc.location,
        time_zone: doc.time_zone.clone(),
        device_time: doc.device_time,
    }
}

/// The garden and what is on `floor` (None: the ground), in drawing order.
/// The ground's labels, dimensions and sensors stay on the ground.
pub fn floor_view(doc: &Document, floor: Option<StoreyId>) -> Cow<'_, Document> {
    if doc.storeys.is_empty() && floor.is_none() {
        return Cow::Borrowed(doc);
    }
    Cow::Owned(cut(doc, |o| {
        o.storey == floor
            || o.storey.is_none()
                && !o.kind.is_house()
                && !matches!(
                    o.kind,
                    ObjectKind::Label { .. }
                        | ObjectKind::Dimension { .. }
                        | ObjectKind::Sensor { .. }
                )
    }))
}

/// The design without the floors above `floor` and the roof over it, to look
/// in. Roofs over lower floors stay.
pub fn up_to(doc: &Document, floor: Option<StoreyId>) -> Document {
    let kept = floor
        .and_then(|id| doc.storeys.iter().position(|s| s.id == id))
        .map_or(0, |i| i + 1);
    let storeys = &doc.storeys[..kept];
    let mut out = cut(doc, |o| {
        let over = o.storey == floor && matches!(o.kind, ObjectKind::Roof { .. });
        !over && o.storey.is_none_or(|f| storeys.iter().any(|s| s.id == f))
    });
    if kept < doc.storeys.len() {
        // as high as it was, so its stairs keep their steps
        out.ground_ceiling = Some(doc.ceiling(None));
    }
    out.storeys.truncate(kept);
    out
}

/// The floor under `floor`; None: the ground.
pub fn floor_below(doc: &Document, floor: StoreyId) -> Option<StoreyId> {
    let i = doc.storeys.iter().position(|s| s.id == floor)?;
    Some(doc.storeys[i.checked_sub(1)?].id)
}

/// The walls of `floor` with open air along any part of one side and a room on
/// the other, in drawing order.
pub fn outer_walls(doc: &Document, floor: Option<StoreyId>) -> Vec<ObjectId> {
    let outlines = wall_outlines(&wall_lines(&floor_view(doc, floor)));
    let rooms = spaces(&outlines);
    outlines
        .iter()
        .filter(|w| {
            let beside = beside(w, &outlines, &rooms);
            beside.contains(&Beside::Air) && beside.contains(&Beside::Room)
        })
        .map(|w| w.id)
        .collect()
}

#[derive(PartialEq)]
enum Beside {
    Air,
    Room,
    Wall,
}

/// What lies just beyond both faces of `w`, all along them.
fn beside(w: &WallOutline, all: &[WallOutline], rooms: &[Space]) -> Vec<Beside> {
    let along = w.end - w.start;
    let out = Vec2::new(-along.y, along.x) / along.hypot().max(1e-9) * LOOK_OUT;
    let mut found = Vec::new();
    for ([a, b], out) in [(w.left, out), (w.right, -out)] {
        let steps = (a.distance(b) / LOOK_EVERY).ceil().clamp(1.0, LOOKS_MAX) as usize;
        for i in 0..steps {
            let p = a.lerp(b, (i as f64 + 0.5) / steps as f64) + out;
            found.push(if rooms.iter().any(|r| r.contains(p)) {
                Beside::Room
            } else if all
                .iter()
                .any(|o| o.id != w.id && in_polygon(&o.polygon(), p))
            {
                Beside::Wall
            } else {
                Beside::Air
            });
        }
    }
    found
}

fn in_polygon(poly: &[Point], p: Point) -> bool {
    let mut inside = false;
    for (i, a) in poly.iter().enumerate() {
        let b = poly[(i + 1) % poly.len()];
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (b.x - a.x) * (p.y - a.y) / (b.y - a.y) {
            inside = !inside;
        }
    }
    inside
}
