//! What plants look like, close by and from far away.

mod leaves;
mod levels;
mod look;
mod shapes;

pub use leaves::PlantShape;
pub use levels::choose_levels;
pub use look::{Bloom, Foliage, PlantLook, Proportion, plant_look, proportion};

pub(crate) use look::natural_leaf;
pub use shapes::*;
