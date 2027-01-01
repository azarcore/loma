//! Read-only questions about a document: what is under the cursor, where to snap.

mod floors;
mod hit;
mod house;
mod roofs;
mod snap;
mod stairs;

pub use crate::geometry::{LaidRoof, NoRoof};
pub use floors::{floor_below, floor_view, outer_walls, up_to};
pub use hit::{
    SENSOR_RADIUS, dimension_line, hit_test, hit_test_selectable, hit_test_selectable_where,
    hit_test_where,
};
pub use house::{
    OpeningSpan, WallFrame, clamp_at, house_outlines, house_spaces, opening_span, wall_frame,
    wall_lines,
};
pub use roofs::{houses, lay_roof, lay_roofs, roofs, shown_roofs};
pub use snap::{SnapKind, SnapResult, SnapSettings, snap, snap_angle};
pub use stairs::{climb, room_floor, stairs_of, stairwells};

#[cfg(test)]
pub(crate) mod test_util {
    use crate::command::Command;
    use crate::model::{Document, Object, ObjectKind};

    pub fn doc_with(objs: Vec<ObjectKind>) -> Document {
        let mut d = Document::new("g", 0);
        let l = d.layers[0].id;
        for (i, k) in objs.into_iter().enumerate() {
            d.apply(
                Command::Insert {
                    object: Object::new(format!("{i}"), k, l),
                    index: i,
                },
                0,
            )
            .unwrap();
        }
        d
    }
}
