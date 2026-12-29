//! Curve geometry: shapes made of line, arc and cubic segments, in millimetres.

mod edit;
mod shape;
mod spaces;
mod stairs;
mod walls;

pub use edit::{EdgeEditError, SegmentKind};
pub use kurbo::Point;
pub use shape::{PrimitiveHint, Segment, Shape};
pub use spaces::{Space, spaces};
pub(crate) use stairs::mend_stairs;
pub use stairs::{
    GOING_MAX, GOING_MIN, STAIR_GOING, STAIR_WIDTH, STAIR_WIDTH_MAX, STAIR_WIDTH_MIN, STEPS_MAX,
    StairPlan, Tread, fewest_steps, stair_plan,
};
pub use walls::{WallLine, WallOutline, connected_run, wall_corners, wall_outlines, wall_tees};
