//! Curve geometry: shapes made of line, arc and cubic segments, in millimetres.

mod edit;
mod lay_roof;
mod roofs;
mod shape;
mod spaces;
mod stairs;
mod walls;

pub use edit::{EdgeEditError, SegmentKind};
pub use kurbo::Point;
pub use lay_roof::{LaidRoof, NoRoof};
pub(crate) use lay_roof::{in_ring, lay};
pub use roofs::{
    High, LEAN_TO_PITCH, OVERHANG_MAX, PITCH_MAX, PITCH_MIN, Plane, ROOF_OVERHANG, ROOF_PITCH,
    ROOF_SIDE_MAX, ROOF_SIDE_MIN, RoofFace, RoofLine, RoofLineKind, RoofPlan, mend_roof,
    roof_corners, roof_edge,
};
pub(crate) use roofs::{IN_LINE, RoofPiece, TOUCH, join_roofs, roof_sides};
pub use shape::{PrimitiveHint, Segment, Shape};
pub use spaces::{Space, outsides, spaces};
pub use stairs::{
    GOING_MAX, GOING_MIN, STAIR_GOING, STAIR_WIDTH, STAIR_WIDTH_MAX, STAIR_WIDTH_MIN, STEPS_MAX,
    StairPlan, Tread, fewest_steps, mend_stairs, stair_plan,
};
pub use walls::{WallLine, WallOutline, connected_run, wall_corners, wall_outlines, wall_tees};
