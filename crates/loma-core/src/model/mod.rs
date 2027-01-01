//! The garden design document and everything placed in it.

mod background;
mod care;
mod document;
mod ids;
mod object;
mod plant;
mod storey;

pub use background::{BackgroundImage, CalibrationError};
pub use care::{
    Amount, AmountUnit, CareTask, Health, Job, LogEntry, Photo, PlantCare, Product, ProductKind,
    Repeat, Target,
};
pub use document::{Document, GeoPoint, HOUSE_LAYER, Layer, Tombstone, normalize_degrees};
pub use ids::{LayerId, LogId, ObjectId, ProductId, StoreyId, TaskId};
pub use object::{
    AreaType, Color, Covering, DoorStyle, FloorFinish, LinearKind, Object, ObjectKind, OpeningKind,
    RoofStyle, StairStyle, StructureKind, Style, TurnSide, WallAnchor,
};
pub use plant::{PlantCategory, PlantDef, PlantSymbol};
pub use storey::{
    CEILING_MAX, CEILING_MIN, DEFAULT_CEILING, FLOOR_MM, MAX_FLOORS, Storey, ceiling_below_floor,
};
pub(crate) use storey::{ceiling_ok, mend_ceiling};
