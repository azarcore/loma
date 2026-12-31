//! What plants look like, close by and from far away.

mod leaves;
mod look;
mod shapes;

pub use leaves::PlantShape;
pub use look::{Bloom, Foliage, PlantLook, Proportion, plant_look, proportion};

pub(crate) use look::natural_leaf;
pub use shapes::*;
