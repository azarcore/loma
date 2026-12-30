use serde::{Deserialize, Serialize};

use super::{LayerId, Object, ObjectKind};
use crate::geometry::Point;
use crate::units::is_length;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlantCategory {
    Tree,
    FruitTree,
    Shrub,
    Perennial,
    Annual,
    Grass,
    Climber,
    Vegetable,
    Herb,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlantSymbol {
    Round,
    Star,
    Spiky,
    Leafy,
    Conifer,
}

/// A catalog entry (built-in or user-defined). Spread and height are mature sizes in mm.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlantDef {
    pub id: String,
    pub name: String,
    pub category: PlantCategory,
    pub spread: f64,
    pub height: f64,
    pub symbol: PlantSymbol,
    pub custom: bool,
    /// Other names people search for.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
}

impl PlantDef {
    pub fn is_finite(&self) -> bool {
        is_length(self.spread) && is_length(self.height)
    }

    /// Create a placed plant. Values are copied so later catalog changes never resize it.
    pub fn place(&self, position: Point, layer: LayerId) -> Object {
        Object::new(
            self.name.clone(),
            ObjectKind::Plant {
                position,
                spread: self.spread,
                height: self.height,
                symbol: self.symbol,
                category: self.category,
                catalog_id: Some(self.id.clone()),
            },
            layer,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{LayerId, ObjectKind};

    #[test]
    fn fruit_tree_category_round_trips() {
        let json = serde_json::to_string(&PlantCategory::FruitTree).unwrap();
        assert_eq!(json, "\"fruit_tree\"");
        let back: PlantCategory = serde_json::from_str(&json).unwrap();
        assert_eq!(back, PlantCategory::FruitTree);
    }

    #[test]
    fn placing_a_plant_copies_catalog_values() {
        let mut def = PlantDef {
            id: "lavender".into(),
            name: "Lavender".into(),
            category: PlantCategory::Shrub,
            spread: 600.,
            height: 500.,
            symbol: PlantSymbol::Spiky,
            custom: false,
            aliases: Vec::new(),
        };
        let layer = LayerId::new();
        let o = def.place(Point::new(1., 2.), layer);
        def.spread = 9999.; // later catalog change
        match o.kind {
            ObjectKind::Plant {
                spread, catalog_id, ..
            } => {
                assert_eq!(spread, 600.);
                assert_eq!(catalog_id.as_deref(), Some("lavender"));
            }
            _ => panic!("not a plant"),
        }
        assert_eq!(o.name, "Lavender");
    }
}
