use serde::{Deserialize, Serialize};

use super::{LayerId, ObjectId, PlantCategory, PlantSymbol, StoreyId};
use crate::geometry::{Point, Shape};
use crate::units::is_length;

/// RGBA colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Color(pub u8, pub u8, pub u8, pub u8);

#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
pub struct Style {
    pub fill: Option<Color>,
    pub stroke: Option<Color>,
    pub material: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AreaType {
    Bed,
    Lawn,
    Paving,
    Gravel,
    Water,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinearKind {
    Fence,
    Wall,
    Hedge,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StructureKind {
    Shed,
    Greenhouse,
    Pergola,
    RaisedBed,
    Furniture,
    Other,
}

/// What a door or window is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DoorStyle {
    Single,
    Double,
    Sliding,
}

/// A door or a window in a house wall (heights in mm from the floor).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum OpeningKind {
    Door {
        style: DoorStyle,
        height: f64,
        /// Hinge at the other end.
        flip_hinge: bool,
        /// Opens to the other side of the wall.
        flip_side: bool,
    },
    Window {
        sill: f64,
        head: f64,
    },
}

impl OpeningKind {
    pub fn is_finite(&self) -> bool {
        match self {
            OpeningKind::Door { height, .. } => is_length(*height),
            OpeningKind::Window { sill, head } => is_length(*sill) && is_length(*head),
        }
    }
}

/// What a room's floor is finished with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FloorFinish {
    Wood,
    Tile,
    Carpet,
    Stone,
    Concrete,
    Other,
}

impl FloorFinish {
    pub const ALL: [FloorFinish; 6] = [
        FloorFinish::Wood,
        FloorFinish::Tile,
        FloorFinish::Carpet,
        FloorFinish::Stone,
        FloorFinish::Concrete,
        FloorFinish::Other,
    ];
}

/// How stairs run on the plan.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StairStyle {
    Straight,
    /// A quarter turn on a landing.
    L,
    /// Back beside itself from a landing.
    U,
}

/// Which way L and U stairs turn, seen going up.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TurnSide {
    Left,
    Right,
}

/// The shape of a piece of roof.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoofStyle {
    /// Two slopes up to a ridge, with a wall at each end.
    Gable,
    /// Slopes on all four sides.
    Hip,
    /// One slope.
    Slope,
    Flat,
}

/// What a roof is covered with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Covering {
    Tiles,
    Slate,
    Metal,
    Felt,
}

/// Where something sits on a house wall: `at` is the distance along it from
/// its start. (What else hangs on walls later adds its own optional fields,
/// such as a face or a height, here.)
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct WallAnchor {
    pub wall: ObjectId,
    pub at: f64,
}

/// What an object is, with its geometry. All lengths in millimetres.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ObjectKind {
    PlotBoundary {
        shape: Shape,
    },
    Area {
        area_type: AreaType,
        shape: Shape,
    },
    Path {
        shape: Shape,
        width: f64,
    },
    Linear {
        kind: LinearKind,
        shape: Shape,
        thickness: f64,
        height: f64,
    },
    Structure {
        kind: StructureKind,
        footprint: Shape,
        height: f64,
    },
    Plant {
        position: Point,
        spread: f64,
        height: f64,
        symbol: PlantSymbol,
        category: PlantCategory,
        catalog_id: Option<String>,
    },
    Label {
        position: Point,
        text: String,
        size: f64,
    },
    Dimension {
        from: Point,
        to: Point,
        offset: f64,
    },
    /// A house wall: one straight piece, by its centreline. How it meets
    /// other walls is worked out (see `geometry::wall_outlines`), never saved.
    Wall {
        start: Point,
        end: Point,
        thickness: f64,
        height: f64,
    },
    /// A door or window on a house wall, by its centre.
    Opening {
        on: WallAnchor,
        width: f64,
        kind: OpeningKind,
    },
    /// A room's floor. With `seed`, it was filled from that point inside its
    /// walls and is filled again when they change.
    Room {
        shape: Shape,
        /// What stands free inside it, left out of its floor.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        holes: Vec<Shape>,
        floor: FloorFinish,
        height: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seed: Option<Point>,
    },
    /// A sensor placed where it really is; `device` is its id on the Loma Hub
    /// and `reading` the reading its pin shows (None: the default one).
    Sensor {
        device: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reading: Option<String>,
        position: Point,
    },
    /// A piece of furniture: a `width` × `depth` box turned by `rotation`
    /// degrees (clockwise on the plan) about its centre.
    Furniture {
        catalog_id: String,
        center: Point,
        width: f64,
        depth: f64,
        height: f64,
        rotation: f64,
    },
    /// Stairs up to the next floor. How many steps, how high and how long is
    /// worked out (see `query::stairs_of`), as is the opening above them.
    Stairs {
        /// The middle of the first step's front edge.
        foot: Point,
        /// Which way they go up: 0 is up the plan, 90 to the right.
        rotation: f64,
        style: StairStyle,
        turn: TurnSide,
        width: f64,
        /// How deep a step is.
        going: f64,
        /// How many steps up; None: as many as it takes.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        steps: Option<u32>,
        /// Steps before the turn of an L; None: half of them.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        turn_after: Option<u32>,
    },
    /// A rectangular piece of roof on the walls of its floor. How high it
    /// stands and how it meets other pieces is worked out (see
    /// `query::roofs`), never saved.
    Roof {
        center: Point,
        /// Along the ridge, between the walls' outer faces, as is `width`.
        length: f64,
        width: f64,
        /// At 0 the ridge runs across the plan and a single slope falls down it.
        rotation: f64,
        style: RoofStyle,
        /// Degrees from level.
        pitch: f64,
        /// How far it goes on past the walls.
        overhang: f64,
        covering: Covering,
    },
}

/// Anything placed in the design.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Object {
    pub id: ObjectId,
    pub name: String,
    pub kind: ObjectKind,
    pub style: Style,
    pub layer: LayerId,
    /// The floor it is on; None: the ground (or the garden).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub storey: Option<StoreyId>,
    pub locked: bool,
    pub revision: u64,
    /// Unix epoch milliseconds of the last change.
    pub modified: i64,
}

impl ObjectKind {
    /// True when every number in the geometry is finite, and every length and
    /// coordinate one a design can have (see `is_length`).
    pub fn is_finite(&self) -> bool {
        let pt = |p: &Point| is_length(p.x) && is_length(p.y);
        match self {
            ObjectKind::PlotBoundary { shape } | ObjectKind::Area { shape, .. } => {
                shape.is_finite()
            }
            ObjectKind::Path { shape, width } => shape.is_finite() && is_length(*width),
            ObjectKind::Linear {
                shape,
                thickness,
                height,
                ..
            } => shape.is_finite() && is_length(*thickness) && is_length(*height),
            ObjectKind::Structure {
                footprint, height, ..
            } => footprint.is_finite() && is_length(*height),
            ObjectKind::Plant {
                position,
                spread,
                height,
                ..
            } => pt(position) && is_length(*spread) && is_length(*height),
            ObjectKind::Label { position, size, .. } => pt(position) && is_length(*size),
            ObjectKind::Dimension { from, to, offset } => pt(from) && pt(to) && is_length(*offset),
            ObjectKind::Wall {
                start,
                end,
                thickness,
                height,
            } => pt(start) && pt(end) && is_length(*thickness) && is_length(*height),
            ObjectKind::Opening { on, width, kind } => {
                is_length(on.at) && is_length(*width) && kind.is_finite()
            }
            ObjectKind::Room {
                shape,
                holes,
                height,
                seed,
                ..
            } => {
                shape.is_finite()
                    && holes.iter().all(Shape::is_finite)
                    && is_length(*height)
                    && seed.as_ref().is_none_or(pt)
            }
            ObjectKind::Sensor { position, .. } => pt(position),
            ObjectKind::Furniture {
                center,
                width,
                depth,
                height,
                rotation,
                ..
            } => {
                pt(center)
                    && is_length(*width)
                    && is_length(*depth)
                    && is_length(*height)
                    && rotation.is_finite()
            }
            ObjectKind::Stairs {
                foot,
                rotation,
                width,
                going,
                ..
            } => pt(foot) && rotation.is_finite() && is_length(*width) && is_length(*going),
            ObjectKind::Roof {
                center,
                length,
                width,
                rotation,
                pitch,
                overhang,
                ..
            } => {
                pt(center)
                    && rotation.is_finite()
                    && [length, width, pitch, overhang]
                        .into_iter()
                        .all(|v| is_length(*v))
            }
        }
    }

    /// True for walls, openings, rooms, furniture, stairs and roofs.
    pub fn is_house(&self) -> bool {
        matches!(
            self,
            ObjectKind::Wall { .. }
                | ObjectKind::Opening { .. }
                | ObjectKind::Room { .. }
                | ObjectKind::Furniture { .. }
                | ObjectKind::Stairs { .. }
                | ObjectKind::Roof { .. }
        )
    }

    /// The four corners of a furniture piece's footprint (None for other kinds).
    pub fn furniture_corners(&self) -> Option<[Point; 4]> {
        let ObjectKind::Furniture {
            center,
            width,
            depth,
            rotation,
            ..
        } = self
        else {
            return None;
        };
        let (s, c) = rotation.to_radians().sin_cos();
        let (hw, hd) = (width / 2.0, depth / 2.0);
        Some(
            [(-hw, -hd), (hw, -hd), (hw, hd), (-hw, hd)]
                .map(|(x, y)| Point::new(center.x + x * c - y * s, center.y + x * s + y * c)),
        )
    }
}

impl Object {
    pub fn new(name: impl Into<String>, kind: ObjectKind, layer: LayerId) -> Object {
        Object {
            id: ObjectId::new(),
            name: name.into(),
            kind,
            style: Style::default(),
            layer,
            storey: None,
            locked: false,
            revision: 0,
            modified: 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{Point, Shape};
    use crate::model::LayerId;

    #[test]
    fn object_kind_json_is_tagged() {
        let o = Object::new(
            "Bed",
            ObjectKind::Area {
                area_type: AreaType::Bed,
                shape: Shape::rect(Point::ZERO, 1., 1.),
            },
            LayerId::new(),
        );
        let v: serde_json::Value = serde_json::to_value(&o).unwrap();
        assert_eq!(v["kind"]["type"], "area");
        assert_eq!(v["kind"]["area_type"], "bed");
    }
}
