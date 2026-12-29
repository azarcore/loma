//! Curve geometry: shapes made of line, arc and cubic segments, in millimetres.

mod edit;
mod shape;
mod spaces;
mod walls;

pub use edit::{EdgeEditError, SegmentKind};
pub use kurbo::Point;
pub use shape::{PrimitiveHint, Segment, Shape};
pub use spaces::{Space, spaces};
pub use walls::{WallLine, WallOutline, connected_run, wall_corners, wall_outlines, wall_tees};
