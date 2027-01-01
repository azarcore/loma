//! Roofs on the plan: dashed lines over your head, where the eaves, ridges,
//! hips and valleys are. Nothing is filled, so the rooms stay in view.

use kurbo::BezPath;
use loma_core::geometry::{RoofLineKind, RoofPlan};
use loma_core::model::{Color, ObjectId};

use crate::render::{RenderItem, RenderShape};

const INK: Color = Color(43, 58, 48, 255);

pub(crate) fn items(roof: &RoofPlan, selection: &[ObjectId]) -> Vec<RenderItem> {
    let path = |eaves: bool| {
        let mut p = BezPath::new();
        for l in &roof.lines {
            if (l.kind == RoofLineKind::Eaves) == eaves {
                p.move_to(l.a.at);
                p.line_to(l.b.at);
            }
        }
        p
    };
    [(true, "roof"), (false, "roof-lines")]
        .into_iter()
        .map(|(eaves, class)| (path(eaves), class, eaves))
        .filter(|(p, ..)| !p.elements().is_empty())
        .map(|(p, class, eaves)| RenderItem {
            id: roof.id,
            shape: RenderShape::Path {
                d: p.to_svg(),
                closed: false,
            },
            fill: None,
            stroke: Some(INK),
            stroke_width: None,
            selected: eaves && selection.contains(&roof.id),
            class,
            faded: false,
        })
        .collect()
}
