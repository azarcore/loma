//! What plants look like, close by and from far away.

mod cover;
mod leaves;
mod levels;
mod look;
mod shapes;

pub use cover::{Cover, Growth};
pub use leaves::PlantShape;
pub use levels::choose_levels;
pub use look::{Bloom, Foliage, PlantLook, Proportion, plant_look, proportion};

pub(crate) use cover::{BEHIND, cover};
pub(crate) use look::natural_leaf;
pub use shapes::*;
