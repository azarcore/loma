//! The floors of a house. The ground floor is always there and has no entry of
//! its own; the design lists the floors above it, lowest first.

use serde::{Deserialize, Serialize};

use super::{Document, StoreyId};

/// What lies between a ceiling and the floor above it (mm).
pub const FLOOR_MM: f64 = 300.0;
pub const DEFAULT_CEILING: f64 = 2500.0;
pub const CEILING_MIN: f64 = 1800.0;
pub const CEILING_MAX: f64 = 6000.0;
/// The most floors a house has, the ground floor included.
pub const MAX_FLOORS: usize = 10;

/// A floor above the ground.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Storey {
    pub id: StoreyId,
    /// What the person called it; empty: named by where it is.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// From its floor to its ceiling (mm).
    pub ceiling: f64,
}

pub(crate) fn ceiling_ok(mm: f64) -> bool {
    (CEILING_MIN..=CEILING_MAX).contains(&mm)
}

/// A ceiling from outside (a file), brought into range.
pub(crate) fn mend_ceiling(mm: f64) -> f64 {
    if mm.is_finite() {
        mm.clamp(CEILING_MIN, CEILING_MAX)
    } else {
        DEFAULT_CEILING
    }
}

/// The ceiling of `floor` when there is another floor on top of it. `ground`
/// is the ground's ceiling, `above` the floors above it.
pub fn ceiling_below_floor(
    ground: Option<f64>,
    above: &[Storey],
    floor: Option<StoreyId>,
) -> Option<f64> {
    let ceiling = match floor {
        None => ground.unwrap_or(DEFAULT_CEILING),
        Some(id) => above.iter().find(|s| s.id == id)?.ceiling,
    };
    (above.last().map(|s| s.id) != floor).then_some(ceiling)
}

impl Document {
    pub fn storey(&self, id: StoreyId) -> Option<&Storey> {
        self.storeys.iter().find(|s| s.id == id)
    }

    /// How high the rooms on `floor` (None: the ground) are.
    pub fn ceiling(&self, floor: Option<StoreyId>) -> f64 {
        match floor {
            Some(id) => self.storey(id).map(|s| s.ceiling),
            None => self.ground_ceiling,
        }
        .unwrap_or(DEFAULT_CEILING)
    }

    /// From where to where above the ground (mm) a wall or room `height` high
    /// on `floor` reaches: over the floor it stands on, up to the floor above.
    pub fn reach(&self, floor: Option<StoreyId>, height: f64) -> (f64, f64) {
        let level = self.level(floor);
        let lid = ceiling_below_floor(self.ground_ceiling, &self.storeys, floor);
        let bottom = if floor.is_some() {
            level - FLOOR_MM
        } else {
            0.0
        };
        (
            bottom.max(0.0),
            level + lid.map_or(height, |l| height.min(l)),
        )
    }

    /// How far `floor` is above the ground (mm).
    pub fn level(&self, floor: Option<StoreyId>) -> f64 {
        let below = floor
            .and_then(|id| self.storeys.iter().position(|s| s.id == id))
            .map(|i| &self.storeys[..i]);
        below.map_or(0.0, |below| {
            below
                .iter()
                .map(|s| s.ceiling)
                .chain([self.ceiling(None)])
                .map(|c| c + FLOOR_MM)
                .sum()
        })
    }
}
