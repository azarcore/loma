use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use uuid::Uuid;

use super::{
    BackgroundImage, CareTask, LayerId, LogEntry, Object, ObjectId, PlantCare, PlantDef, Product,
    Storey, mend_ceiling,
};
use crate::io::SCHEMA_VERSION;
use crate::units::{UnitSystem, is_length};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    pub id: LayerId,
    pub name: String,
    pub visible: bool,
    pub locked: bool,
}

impl Layer {
    /// The layer a new design starts with.
    fn default_layer() -> Layer {
        Layer {
            id: LayerId::new(),
            name: "Garden".into(),
            visible: true,
            locked: false,
        }
    }
}

/// The layer house objects go on.
pub const HOUSE_LAYER: &str = "House";

/// Marker left behind when an object is deleted, so future sync can see the delete.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tombstone {
    pub id: ObjectId,
    pub revision: u64,
    pub modified: i64,
}

/// A whole garden design.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Document {
    pub schema_version: u32,
    pub id: Uuid,
    pub name: String,
    pub created: i64,
    pub modified: i64,
    pub units: UnitSystem,
    pub layers: Vec<Layer>,
    /// The floors above the ground, lowest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub storeys: Vec<Storey>,
    /// The ground floor's ceiling height (mm), once there is a floor above it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ground_ceiling: Option<f64>,
    /// Drawing order: first is bottom.
    pub objects: Vec<Object>,
    pub tombstones: Vec<Tombstone>,
    pub background: Option<BackgroundImage>,
    pub custom_plants: Vec<PlantDef>,
    /// Prices for the garden list, per metric unit, by list row key.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub prices: BTreeMap<String, f64>,
    /// What the prices are in, as the person typed it (e.g. "€").
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub currency: String,
    /// Gravel depth for the garden list (mm); None means the default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gravel_depth: Option<f64>,
    /// Health, notes and photos of plants and hedges, by object id. Kept when
    /// the object is deleted so its history still reads.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub care: BTreeMap<ObjectId, PlantCare>,
    /// Jobs done in the garden, in no particular order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub log: Vec<LogEntry>,
    /// The person's products library.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub products: Vec<Product>,
    /// Repeating care jobs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tasks: Vec<CareTask>,
    /// True north: degrees clockwise from the top of the plan, in [0, 360).
    /// 0 means north is straight up.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub north: f64,
    /// Where the garden is on Earth, for the sun. Rounded to about 1 km.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<GeoPoint>,
    /// The garden's time zone (an IANA name such as "Australia/Sydney"),
    /// for showing sun times in the garden's own clock.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_zone: Option<String>,
    /// Show times in the device's clock instead of the garden's.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub device_time: bool,
}

/// A place on Earth in decimal degrees (north and east positive).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct GeoPoint {
    pub lat: f64,
    pub lon: f64,
}

impl GeoPoint {
    /// A checked place, rounded to 2 decimal places (about 1 km); `None` when
    /// out of range or not a number.
    pub fn new(lat: f64, lon: f64) -> Option<GeoPoint> {
        let ok = lat.is_finite()
            && lon.is_finite()
            && (-90.0..=90.0).contains(&lat)
            && (-180.0..=180.0).contains(&lon);
        // +0.0 so a rounded -0.004 doesn't save as "-0"
        let round = |v: f64| (v * 100.0).round() / 100.0 + 0.0;
        ok.then(|| GeoPoint {
            lat: round(lat),
            lon: round(lon),
        })
    }
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

/// An angle in degrees, brought into [0, 360).
pub fn normalize_degrees(deg: f64) -> f64 {
    let d = deg.rem_euclid(360.0);
    // rem_euclid of a tiny negative rounds to 360
    if d >= 360.0 { 0.0 } else { d }
}

impl Document {
    pub fn new(name: impl Into<String>, now_ms: i64) -> Document {
        Document {
            schema_version: SCHEMA_VERSION,
            id: Uuid::new_v4(),
            name: name.into(),
            created: now_ms,
            modified: now_ms,
            units: UnitSystem::default(),
            layers: vec![Layer::default_layer()],
            storeys: Vec::new(),
            ground_ceiling: None,
            objects: Vec::new(),
            tombstones: Vec::new(),
            background: None,
            custom_plants: Vec::new(),
            prices: BTreeMap::new(),
            currency: String::new(),
            gravel_depth: None,
            care: BTreeMap::new(),
            log: Vec::new(),
            products: Vec::new(),
            tasks: Vec::new(),
            north: 0.0,
            location: None,
            time_zone: None,
            device_time: false,
        }
    }

    /// True when the design has walls, openings, rooms, furniture or stairs.
    pub fn has_house(&self) -> bool {
        self.objects.iter().any(|o| o.kind.is_house())
    }

    /// True when sensors are placed on the plan.
    pub fn has_sensors(&self) -> bool {
        self.objects
            .iter()
            .any(|o| matches!(o.kind, super::ObjectKind::Sensor { .. }))
    }

    /// Fix a document that came from outside (a file, storage): give it a
    /// layer if it has none, move objects on missing layers to the first
    /// layer, give objects that share an id their own, drop openings whose wall is gone, and bring what is on a missing
    /// floor down to the ground. Returns true when anything changed.
    pub fn repair(&mut self) -> bool {
        let mut changed = false;
        if self.layers.is_empty() {
            self.layers.push(Layer::default_layer());
            changed = true;
        }
        // north from outside may be any angle (or garbage): keep it in [0, 360)
        let north = if self.north.is_finite() {
            normalize_degrees(self.north)
        } else {
            0.0
        };
        if north != self.north {
            self.north = north;
            changed = true;
        }
        if let Some(p) = self.location {
            let checked = GeoPoint::new(p.lat, p.lon);
            if checked != Some(p) {
                self.location = checked;
                changed = true;
            }
        }
        changed |= self.repair_ids();
        // an opening whose wall is gone (hand-edited file) is dropped
        let before = self.objects.len();
        let walls: std::collections::HashSet<ObjectId> = self
            .objects
            .iter()
            .filter(|o| matches!(o.kind, super::ObjectKind::Wall { .. }))
            .map(|o| o.id)
            .collect();
        self.objects.retain(|o| match &o.kind {
            super::ObjectKind::Opening { on, .. } => walls.contains(&on.wall),
            _ => true,
        });
        if self.objects.len() != before {
            changed = true;
        }
        let first = self.layers[0].id;
        let known: std::collections::HashSet<LayerId> = self.layers.iter().map(|l| l.id).collect();
        for object in &mut self.objects {
            if !known.contains(&object.layer) {
                object.layer = first;
                changed = true;
            }
        }
        for object in &mut self.objects {
            changed |= crate::geometry::mend_stairs(&mut object.kind);
            changed |= crate::geometry::mend_roof(&mut object.kind);
        }
        self.repair_floors() || changed
    }

    /// The part of [`Document::repair`] about ids: objects that share one get
    /// their own, or deleting one could never be undone. The first keeps it,
    /// but a wall goes before anything else: openings know their wall by id.
    fn repair_ids(&mut self) -> bool {
        let mut keeper = std::collections::HashMap::new();
        for (i, o) in self.objects.iter().enumerate() {
            let wall = matches!(o.kind, super::ObjectKind::Wall { .. });
            let kept = keeper.entry(o.id).or_insert((i, wall));
            if wall && !kept.1 {
                *kept = (i, wall);
            }
        }
        if keeper.len() == self.objects.len() {
            return false;
        }
        for (i, o) in self.objects.iter_mut().enumerate() {
            if keeper[&o.id].0 != i {
                o.id = ObjectId::new();
            }
        }
        true
    }

    /// The part of [`Document::repair`] about floors.
    fn repair_floors(&mut self) -> bool {
        let mut changed = false;
        let mut seen = std::collections::HashSet::new();
        let before = self.storeys.len();
        self.storeys.retain(|s| seen.insert(s.id));
        changed |= self.storeys.len() != before;
        let ceilings = self.storeys.iter_mut().map(|s| &mut s.ceiling);
        for c in ceilings.chain(&mut self.ground_ceiling) {
            let mended = mend_ceiling(*c);
            if mended != *c {
                *c = mended;
                changed = true;
            }
        }
        for o in &mut self.objects {
            if o.storey.is_some_and(|s| !seen.contains(&s)) {
                o.storey = None;
                changed = true;
            }
        }
        // a door is on the floor its wall is on
        let walls: std::collections::HashMap<ObjectId, _> = self
            .objects
            .iter()
            .filter(|o| matches!(o.kind, super::ObjectKind::Wall { .. }))
            .map(|o| (o.id, o.storey))
            .collect();
        for o in &mut self.objects {
            if let super::ObjectKind::Opening { on, .. } = &o.kind
                && let Some(floor) = walls.get(&on.wall)
                && o.storey != *floor
            {
                o.storey = *floor;
                changed = true;
            }
        }
        changed
    }

    /// True when the whole document can be saved and opened: no NaN, infinite
    /// numbers or impossible lengths (see `is_length`).
    pub fn is_finite(&self) -> bool {
        self.objects.iter().all(|o| o.kind.is_finite())
            && self
                .background
                .as_ref()
                .is_none_or(BackgroundImage::is_finite)
            && self.custom_plants.iter().all(PlantDef::is_finite)
            && self
                .storeys
                .iter()
                .map(|s| s.ceiling)
                .chain(self.ground_ceiling)
                .all(is_length)
    }

    pub fn object(&self, id: ObjectId) -> Option<&Object> {
        self.objects.iter().find(|o| o.id == id)
    }

    pub fn index_of(&self, id: ObjectId) -> Option<usize> {
        self.objects.iter().position(|o| o.id == id)
    }

    pub fn layer(&self, id: LayerId) -> Option<&Layer> {
        self.layers.iter().find(|l| l.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_document_has_default_layer() {
        let d = Document::new("My garden", 1_700_000_000_000);
        assert_eq!(d.layers.len(), 1);
        assert_eq!(d.layers[0].name, "Garden");
        assert_eq!(d.created, 1_700_000_000_000);
        assert_eq!(d.schema_version, SCHEMA_VERSION);
    }
}
