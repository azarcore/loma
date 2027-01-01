//! Turns a document into a flat list of things to draw (in world mm).

use loma_core::geometry::{Point, Shape};
use loma_core::model::{
    AreaType, Color, Document, LinearKind, ObjectId, ObjectKind, PlantCategory, PlantSymbol,
    StoreyId,
};
use loma_core::query::{dimension_line, floor_below, floor_view};
use loma_core::units::format_length;

use crate::stairs_drawing::Seen;

#[derive(Clone, Debug, PartialEq)]
pub enum RenderShape {
    /// SVG path data in world mm.
    Path {
        d: String,
        closed: bool,
    },
    /// A plant canopy: drawn as a symbol of radius `r` (half the spread).
    Plant {
        center: Point,
        r: f64,
        symbol: PlantSymbol,
        category: PlantCategory,
        /// Flower or fruit colour, from the catalog; `None` = shows none.
        flower: Option<Color>,
    },
    Line {
        from: Point,
        to: Point,
    },
    /// A sensor from the Hub: the app draws it with its live reading.
    Pin {
        at: Point,
        device: String,
        reading: Option<String>,
    },
    /// `size` in mm; 0 means "default screen size".
    Text {
        at: Point,
        text: String,
        size: f64,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct RenderItem {
    pub id: ObjectId,
    pub shape: RenderShape,
    pub fill: Option<Color>,
    pub stroke: Option<Color>,
    /// World mm; `None` = thin screen-space hairline.
    pub stroke_width: Option<f64>,
    pub selected: bool,
    /// Style key for the renderer (e.g. "lawn", "bed", "fence", "plant").
    pub class: &'static str,
    /// Part of the design not being worked on: drawn faded, not pickable.
    pub faded: bool,
}

/// Style key for an object kind; see [`RenderItem::class`].
pub fn style_class(kind: &ObjectKind) -> &'static str {
    match kind {
        ObjectKind::PlotBoundary { .. } => "plot",
        ObjectKind::Area { area_type, .. } => match area_type {
            AreaType::Bed => "bed",
            AreaType::Lawn => "lawn",
            AreaType::Paving => "paving",
            AreaType::Gravel => "gravel",
            AreaType::Water => "water",
            AreaType::Other => "area",
        },
        ObjectKind::Path { .. } => "path",
        ObjectKind::Linear { kind, .. } => match kind {
            LinearKind::Fence => "fence",
            LinearKind::Wall => "wall",
            LinearKind::Hedge => "hedge",
        },
        ObjectKind::Structure { .. } => "structure",
        ObjectKind::Plant { .. } => "plant",
        ObjectKind::Label { .. } => "label",
        ObjectKind::Dimension { .. } => "dimension",
        ObjectKind::Wall { .. } => "house-wall",
        ObjectKind::Opening { .. } => "opening",
        ObjectKind::Room { .. } => "room",
        ObjectKind::Furniture { .. } => "furniture",
        ObjectKind::Stairs { .. } => "stairs",
        ObjectKind::Roof { .. } => "roof",
        ObjectKind::Sensor { .. } => "sensor",
    }
}

const INK: Color = Color(43, 58, 48, 255);

/// Default (fill, stroke) colours for each kind of object.
pub fn default_style(kind: &ObjectKind) -> (Option<Color>, Option<Color>) {
    match kind {
        ObjectKind::PlotBoundary { .. } => (None, Some(INK)),
        ObjectKind::Area { area_type, .. } => {
            let (fill, edge) = match area_type {
                AreaType::Lawn => (Color(169, 203, 126, 255), Color(111, 154, 72, 255)),
                AreaType::Bed => (Color(156, 116, 88, 255), Color(110, 78, 56, 255)),
                AreaType::Paving => (Color(217, 211, 199, 255), Color(160, 152, 136, 255)),
                AreaType::Gravel => (Color(230, 223, 207, 255), Color(168, 157, 132, 255)),
                AreaType::Water => (Color(134, 190, 219, 255), Color(91, 147, 181, 255)),
                AreaType::Other => (Color(210, 210, 196, 255), Color(150, 150, 136, 255)),
            };
            (Some(fill), Some(edge))
        }
        ObjectKind::Structure { .. } => (
            Some(Color(196, 154, 108, 255)),
            Some(Color(110, 78, 51, 255)),
        ),
        ObjectKind::Path { .. } => (None, Some(Color(230, 217, 188, 255))),
        ObjectKind::Linear { kind, .. } => {
            let c = match kind {
                LinearKind::Fence => Color(138, 100, 64, 255),
                LinearKind::Wall => Color(169, 163, 151, 255),
                LinearKind::Hedge => Color(78, 122, 69, 255),
            };
            (None, Some(c))
        }
        ObjectKind::Plant { category, .. } => {
            // (fill, outline): a botanical-plate palette, one hue family per kind of plant
            let (fill, edge) = match category {
                PlantCategory::Tree | PlantCategory::FruitTree => {
                    (Color(95, 145, 80, 140), Color(47, 82, 48, 255))
                }
                PlantCategory::Shrub => (Color(127, 174, 94, 220), Color(60, 102, 48, 255)),
                PlantCategory::Perennial => (Color(180, 154, 208, 225), Color(110, 85, 150, 255)),
                PlantCategory::Annual => (Color(238, 142, 122, 225), Color(176, 80, 63, 255)),
                PlantCategory::Grass => (Color(210, 195, 118, 225), Color(142, 127, 53, 255)),
                PlantCategory::Climber => (Color(157, 184, 106, 225), Color(91, 122, 51, 255)),
                PlantCategory::Vegetable => (Color(140, 192, 99, 225), Color(74, 122, 46, 255)),
                PlantCategory::Herb => (Color(167, 185, 160, 225), Color(94, 113, 88, 255)),
                PlantCategory::Other => (Color(158, 187, 138, 225), Color(84, 110, 70, 255)),
            };
            (Some(fill), Some(edge))
        }
        ObjectKind::Label { .. } | ObjectKind::Dimension { .. } | ObjectKind::Sensor { .. } => {
            (None, Some(INK))
        }
        // drawn by the house renderer
        ObjectKind::Wall { .. }
        | ObjectKind::Opening { .. }
        | ObjectKind::Room { .. }
        | ObjectKind::Furniture { .. }
        | ObjectKind::Stairs { .. }
        | ObjectKind::Roof { .. } => (None, Some(INK)),
    }
}

pub fn color_css(c: Color) -> String {
    format!(
        "rgba({},{},{},{:.3})",
        c.0,
        c.1,
        c.2,
        f64::from(c.3) / 255.0
    )
}

/// Give every id in an SVG, and every `url(#…)` that uses one, a suffix. A
/// printed copy sits in the same page as the live plan: with the same ids it
/// would borrow the live plan's patterns, and so its dark colours.
pub fn scope_ids(svg: &str, suffix: &str) -> String {
    let after = |text: String, start: &str, end: char| {
        let mut out = String::with_capacity(text.len() + 256);
        let mut rest = text.as_str();
        while let Some(at) = rest.find(start) {
            let from = at + start.len();
            let Some(len) = rest[from..].find(end) else {
                break;
            };
            out.push_str(&rest[..from + len]);
            out.push_str(suffix);
            rest = &rest[from + len..];
        }
        out.push_str(rest);
        out
    };
    let ids = after(svg.to_string(), " id=\"", '"');
    after(ids, "url(#", ')')
}

/// Outline of `kind` on `floor`, as drawn in move previews.
pub fn outline_in(doc: &Document, floor: Option<StoreyId>, kind: &ObjectKind) -> RenderShape {
    match loma_core::geometry::stair_plan(kind, loma_core::query::climb(doc, floor)) {
        Some(s) => RenderShape::Path {
            d: Shape::polyline(&s.outline, true).to_bez_path().to_svg(),
            closed: true,
        },
        None => outline(kind),
    }
}

/// Outline of an object as drawn in move previews.
pub fn outline(kind: &ObjectKind) -> RenderShape {
    match kind {
        ObjectKind::PlotBoundary { shape }
        | ObjectKind::Area { shape, .. }
        | ObjectKind::Path { shape, .. }
        | ObjectKind::Linear { shape, .. }
        | ObjectKind::Room { shape, .. }
        | ObjectKind::Structure {
            footprint: shape, ..
        } => RenderShape::Path {
            d: shape.to_bez_path().to_svg(),
            closed: shape.closed,
        },
        ObjectKind::Wall { start, end, .. } => RenderShape::Line {
            from: *start,
            to: *end,
        },
        ObjectKind::Furniture { .. } => {
            let c = kind.furniture_corners().unwrap_or_default();
            RenderShape::Path {
                d: Shape::polyline(&c, true).to_bez_path().to_svg(),
                closed: true,
            }
        }
        ObjectKind::Roof { .. } => {
            let c = loma_core::geometry::roof_edge(kind).unwrap_or_default();
            RenderShape::Path {
                d: Shape::polyline(&c, true).to_bez_path().to_svg(),
                closed: true,
            }
        }
        // drawn on its wall, or as long as its floor is high (see
        // `outline_in`); nothing to outline from the kind alone
        ObjectKind::Opening { .. } | ObjectKind::Stairs { .. } => RenderShape::Path {
            d: String::new(),
            closed: false,
        },
        ObjectKind::Plant {
            position,
            spread,
            symbol,
            category,
            catalog_id,
            ..
        } => RenderShape::Plant {
            center: *position,
            r: spread / 2.0,
            symbol: *symbol,
            category: *category,
            flower: crate::catalog::flower_colour(catalog_id.as_deref(), *category),
        },
        ObjectKind::Sensor { position, .. } => RenderShape::Path {
            d: kurbo::Shape::to_path(
                &kurbo::Circle::new(*position, loma_core::query::SENSOR_RADIUS / 2.0),
                0.5,
            )
            .to_svg(),
            closed: true,
        },
        ObjectKind::Label {
            position,
            text,
            size,
        } => RenderShape::Text {
            at: *position,
            text: text.clone(),
            size: *size,
        },
        ObjectKind::Dimension { from, to, offset } => {
            let (a, b) = dimension_line(*from, *to, *offset);
            RenderShape::Line { from: a, to: b }
        }
    }
}

/// Everything visible, bottom to top.
pub fn scene(doc: &Document, selection: &[ObjectId]) -> Vec<RenderItem> {
    let roofs = loma_core::query::shown_roofs(doc);
    let roofs = (roofs.iter()).flat_map(|r| crate::roof_drawing::items(r, selection));
    let mut items = scene_in(doc, &[], selection, None);
    items.extend(roofs);
    items
}

/// Like [`scene`], with rooms open at `wells` (where stairs come up from the
/// floor below) and objects outside `part` (when given) marked faded. Roofs
/// are left to the caller: how they meet takes the whole design.
pub fn scene_in(
    doc: &Document,
    wells: &[Vec<Point>],
    selection: &[ObjectId],
    part: Option<crate::part::Part>,
) -> Vec<RenderItem> {
    let mut items = scene_all(doc, wells, selection);
    if let Some(part) = part {
        for it in &mut items {
            it.faded = doc
                .object(it.id)
                .is_some_and(|o| !crate::part::in_part(&o.kind, part));
        }
    }
    items
}

/// The visible stairs that come up to `floor` from the one below it.
pub fn stairs_up_to(doc: &Document, floor: StoreyId) -> Vec<RenderItem> {
    let below = floor_below(doc, floor);
    doc.objects
        .iter()
        .filter(|o| o.storey == below && doc.layer(o.layer).is_some_and(|l| l.visible))
        .filter_map(|o| Some((o, loma_core::query::stairs_of(doc, o)?)))
        .flat_map(|(o, plan)| crate::stairs_drawing::items(o, &plan, Seen::FromAbove, false))
        .collect()
}

/// The outlines of the visible walls on the floor below `floor`.
pub fn below(doc: &Document, floor: StoreyId) -> Vec<RenderItem> {
    let view = floor_view(doc, floor_below(doc, floor));
    let outlines = loma_core::query::house_outlines(&view);
    view.objects
        .iter()
        .filter(|o| doc.layer(o.layer).is_some_and(|l| l.visible))
        .filter_map(|o| {
            let outline = outlines.get(&o.id)?.polygon();
            Some(RenderItem {
                id: o.id,
                shape: RenderShape::Path {
                    d: loma_core::geometry::Shape::polyline(&outline, true)
                        .to_bez_path()
                        .to_svg(),
                    closed: true,
                },
                fill: None,
                stroke: None,
                stroke_width: None,
                selected: false,
                class: "below-wall",
                faded: false,
            })
        })
        .collect()
}

fn scene_all(doc: &Document, wells: &[Vec<Point>], selection: &[ObjectId]) -> Vec<RenderItem> {
    let mut items = Vec::with_capacity(doc.objects.len());
    let mut openings = Vec::new();
    let walls = loma_core::query::house_outlines(doc);
    for o in &doc.objects {
        if !doc.layer(o.layer).is_some_and(|l| l.visible) {
            continue;
        }
        let (def_fill, def_stroke) = default_style(&o.kind);
        let fill = o.style.fill.or(def_fill);
        let stroke = o.style.stroke.or(def_stroke);
        let selected = selection.contains(&o.id);
        let item = |shape, fill, stroke, stroke_width| RenderItem {
            id: o.id,
            shape,
            fill,
            stroke,
            stroke_width,
            selected,
            class: style_class(&o.kind),
            faded: false,
        };
        let path = |s: &loma_core::geometry::Shape| RenderShape::Path {
            d: s.to_bez_path().to_svg(),
            closed: s.closed,
        };
        match &o.kind {
            ObjectKind::PlotBoundary { shape } => items.push(item(path(shape), None, stroke, None)),
            ObjectKind::Area { shape, .. } => items.push(item(path(shape), fill, stroke, None)),
            ObjectKind::Structure { footprint, .. } => {
                items.push(item(path(footprint), fill, stroke, None))
            }
            ObjectKind::Path { shape, width } => {
                items.push(item(path(shape), None, stroke, Some(*width)))
            }
            ObjectKind::Linear {
                shape, thickness, ..
            } => items.push(item(path(shape), None, stroke, Some(*thickness))),
            ObjectKind::Plant { .. } => items.push(item(outline(&o.kind), fill, stroke, None)),
            ObjectKind::Label {
                position,
                text,
                size,
            } => items.push(item(
                RenderShape::Text {
                    at: *position,
                    text: text.clone(),
                    size: *size,
                },
                None,
                stroke,
                None,
            )),
            ObjectKind::Wall { .. } | ObjectKind::Room { .. } | ObjectKind::Furniture { .. } => {
                items.extend(crate::house_plan::items(doc, wells, &walls, o, selected))
            }
            ObjectKind::Sensor {
                device,
                reading,
                position,
            } => items.push(item(
                RenderShape::Pin {
                    at: *position,
                    device: device.clone(),
                    reading: reading.clone(),
                },
                None,
                None,
                None,
            )),
            ObjectKind::Stairs { .. } => {
                if let Some(plan) = loma_core::query::stairs_of(doc, o) {
                    let seen = Seen::FromTheirFloor;
                    items.extend(crate::stairs_drawing::items(o, &plan, seen, selected));
                }
            }
            // see `roof_drawing`
            ObjectKind::Roof { .. } => {}
            // drawn last, over the walls they cut through
            ObjectKind::Opening { .. } => openings.push((o, selected)),
            ObjectKind::Dimension { from, to, offset } => {
                let (a, b) = dimension_line(*from, *to, *offset);
                items.push(item(
                    RenderShape::Line { from: a, to: b },
                    None,
                    stroke,
                    None,
                ));
                let text = format_length(from.distance(*to), doc.units);
                items.push(item(
                    RenderShape::Text {
                        at: a.midpoint(b),
                        text,
                        size: 0.0,
                    },
                    None,
                    stroke,
                    None,
                ));
            }
        }
    }
    for (o, selected) in openings {
        items.extend(crate::house_plan::opening_items(doc, o, selected));
    }
    items
}

/// The most seats drawn on a sofa, however long it is.
const SEATS_MAX: f64 = 40.0;

/// The marks inside a piece of furniture's outline that say what it is
/// (pillows on a bed, the back and arms of a sofa…), as SVG path data in
/// world mm, turned and placed like the piece. Empty for other kinds.
pub fn furniture_marks(kind: &ObjectKind, symbol: crate::catalog::FurnitureSymbol) -> String {
    use crate::catalog::FurnitureSymbol as Y;
    use kurbo::{Affine, BezPath, Circle, Ellipse, Line, Rect, RoundedRect, Vec2};
    let ObjectKind::Furniture {
        center,
        width,
        depth,
        rotation,
        ..
    } = kind
    else {
        return String::new();
    };
    let (w, d) = (width.max(1.0), depth.max(1.0));
    let (x0, x1, y0, y1) = (-w / 2.0, w / 2.0, -d / 2.0, d / 2.0);
    let mut p = BezPath::new();
    let mut add = |shape: &dyn KurboShape| p.extend(shape.path());
    let line = |ax: f64, ay: f64, bx: f64, by: f64| Line::new((ax, ay), (bx, by));
    let inset = |k: f64| Rect::new(x0 + k, y0 + k, x1 - k, y1 - k);
    let m = w.min(d);
    match symbol {
        Y::Bed => {
            let pillows = if w >= 1200.0 { 2 } else { 1 };
            let gap = 60.0;
            let pw = (w - gap * (pillows as f64 + 1.0)) / pillows as f64;
            for i in 0..pillows {
                let x = x0 + gap + i as f64 * (pw + gap);
                add(&RoundedRect::new(
                    x,
                    y0 + gap,
                    x + pw,
                    y0 + gap + d * 0.15,
                    60.0,
                ));
            }
            add(&line(x0, y0 + d * 0.3, x1, y0 + d * 0.3));
        }
        Y::Sofa | Y::Armchair => {
            let arm = (w * 0.12).min(220.0);
            let back = y0 + d * 0.25;
            add(&line(x0 + arm, y0, x0 + arm, y1));
            add(&line(x1 - arm, y0, x1 - arm, y1));
            add(&line(x0 + arm, back, x1 - arm, back));
            let inner = w - 2.0 * arm;
            let seats = if symbol == Y::Armchair {
                1
            } else {
                (inner / 650.0).round().clamp(1.0, SEATS_MAX) as usize
            };
            for i in 1..seats {
                let x = x0 + arm + inner * i as f64 / seats as f64;
                add(&line(x, back, x, y1));
            }
        }
        Y::Chair => {
            add(&line(x0, y0 + d * 0.18, x1, y0 + d * 0.18));
        }
        Y::Table | Y::Desk => add(&inset(m * 0.06)),
        Y::RoundTable => {
            add(&Ellipse::new((0.0, 0.0), Vec2::new(w / 2.0, d / 2.0), 0.0));
        }
        Y::Wardrobe => {
            add(&line(x0, 0.0, x1, 0.0));
            add(&line(x0, y0, x1, y1));
            add(&line(x0, y1, x1, y0));
        }
        Y::Unit => add(&line(x0, y1 - m * 0.08, x1, y1 - m * 0.08)),
        Y::Fridge => {
            add(&line(x0, y0, x1, y1));
            add(&line(x0, y1, x1, y0));
        }
        Y::Cooker => {
            let r = m * 0.17;
            for (cx, cy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                add(&Circle::new((cx * w / 4.0, cy * d / 4.0), r));
            }
        }
        Y::Sink => {
            let bowl = Rect::new(
                x0 + m * 0.1,
                y0 + m * 0.1,
                (x0 + x1) / 2.0 + w * 0.1,
                y1 - m * 0.1,
            );
            add(&RoundedRect::from_rect(bowl, m * 0.08));
            add(&Circle::new(bowl.center(), m * 0.04));
        }
        Y::Bath => {
            add(&RoundedRect::from_rect(inset(m * 0.09), m * 0.25));
            add(&Circle::new((x1 - m * 0.3, 0.0), m * 0.05));
        }
        Y::Shower => {
            add(&line(x0, y0, x1, y1));
            add(&line(x0, y1, x1, y0));
            add(&Circle::new((0.0, 0.0), m * 0.06));
        }
        Y::Wc => {
            add(&Rect::new(x0, y0, x1, y0 + d * 0.27));
            let r = Vec2::new(w * 0.42, d * 0.33);
            add(&Ellipse::new((0.0, y1 - r.y - d * 0.04), r, 0.0));
        }
        Y::Basin => {
            add(&Ellipse::new(
                (0.0, d * 0.05),
                Vec2::new(w * 0.38, d * 0.33),
                0.0,
            ));
            add(&Circle::new((0.0, d * 0.05), m * 0.05));
        }
        Y::Other => {}
    }
    let place = Affine::translate(center.to_vec2()) * Affine::rotate(rotation.to_radians());
    (place * p).to_svg()
}

/// Something kurbo can turn into a path (for `furniture_marks`).
trait KurboShape {
    fn path(&self) -> kurbo::BezPath;
}

impl<T: kurbo::Shape> KurboShape for T {
    fn path(&self) -> kurbo::BezPath {
        self.to_path(0.5)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::{doc_with, lawn_rect, plant_at};
    use loma_core::command::Command;
    use loma_core::geometry::Shape;
    use loma_core::model::PlantSymbol;

    #[test]
    fn scene_follows_z_order_and_skips_hidden_layers() {
        let mut d = doc_with(vec![lawn_rect(), plant_at(1000., 1000., 600.)]);
        let s = scene(&d, &[]);
        assert_eq!(s.len(), 2);
        assert!(matches!(s[1].shape, RenderShape::Plant { r, .. } if r == 300.));
        let mut l = d.layers[0].clone();
        l.visible = false;
        d.apply(Command::UpsertLayer { layer: l }, 1).unwrap();
        assert!(scene(&d, &[]).is_empty());
    }

    #[test]
    fn path_uses_its_width_as_stroke() {
        let d = doc_with(vec![ObjectKind::Path {
            shape: Shape::polyline(&[Point::ZERO, Point::new(5000., 0.)], false),
            width: 900.,
        }]);
        let it = &scene(&d, &[])[0];
        assert_eq!(it.stroke_width, Some(900.));
        assert_eq!(it.fill, None);
        assert!(matches!(&it.shape, RenderShape::Path { closed: false, d } if d.starts_with('M')));
    }

    #[test]
    fn dimension_renders_offset_line_and_length_text() {
        let d = doc_with(vec![ObjectKind::Dimension {
            from: Point::ZERO,
            to: Point::new(1000., 0.),
            offset: 500.,
        }]);
        let s = scene(&d, &[]);
        assert_eq!(s.len(), 2);
        assert_eq!(
            s[0].shape,
            RenderShape::Line {
                from: Point::new(0., 500.),
                to: Point::new(1000., 500.)
            }
        );
        assert!(matches!(&s[1].shape, RenderShape::Text { text, .. } if text == "1.00 m"));
    }

    #[test]
    fn selection_and_style_override() {
        let mut d = doc_with(vec![lawn_rect()]);
        let id = d.objects[0].id;
        let mut o = d.objects[0].clone();
        o.style.fill = Some(Color(1, 2, 3, 255));
        d.apply(Command::Replace { object: o }, 1).unwrap();
        let it = &scene(&d, &[id])[0];
        assert!(it.selected);
        assert_eq!(it.fill, Some(Color(1, 2, 3, 255)));
    }

    #[test]
    fn scope_ids_renames_ids_and_their_uses() {
        let s = scope_ids(
            r##"<pattern id="m-soil"/><path fill="url(#m-soil)" class="id"/>"##,
            "-out",
        );
        assert_eq!(
            s,
            r##"<pattern id="m-soil-out"/><path fill="url(#m-soil-out)" class="id"/>"##
        );
    }

    #[test]
    fn css_colour() {
        assert_eq!(color_css(Color(10, 20, 30, 255)), "rgba(10,20,30,1.000)");
    }

    #[test]
    fn plants_render_as_canopy_symbols() {
        let d = doc_with(vec![plant_at(1000., 1000., 600.)]);
        let it = &scene(&d, &[])[0];
        assert_eq!(
            it.shape,
            RenderShape::Plant {
                center: Point::new(1000., 1000.),
                r: 300.,
                symbol: PlantSymbol::Round,
                category: PlantCategory::Shrub,
                flower: None,
            }
        );
        assert_eq!(it.class, "plant");
    }

    #[test]
    fn items_carry_a_style_class() {
        let classes: Vec<&str> = scene(&doc_with(crate::test_util::all_kinds_sample()), &[])
            .iter()
            .map(|i| i.class)
            .collect();
        assert_eq!(
            classes,
            vec![
                "plot",
                "lawn",
                "path",
                "hedge",
                "structure",
                "plant",
                "label",
                "dimension",
                "dimension"
            ]
        );
    }

    #[test]
    fn plants_are_coloured_by_category() {
        let plant = |category| ObjectKind::Plant {
            position: Point::ZERO,
            spread: 600.,
            height: 500.,
            symbol: PlantSymbol::Round,
            category,
            catalog_id: None,
        };
        let cats = [
            PlantCategory::Tree,
            PlantCategory::Shrub,
            PlantCategory::Perennial,
            PlantCategory::Annual,
            PlantCategory::Grass,
            PlantCategory::Herb,
        ];
        let fills: Vec<_> = cats
            .iter()
            .map(|c| default_style(&plant(*c)).0.unwrap())
            .collect();
        for (i, a) in fills.iter().enumerate() {
            for b in &fills[i + 1..] {
                assert_ne!(
                    (a.0, a.1, a.2),
                    (b.0, b.1, b.2),
                    "categories need distinct colours"
                );
            }
        }
        // tree canopies stay see-through so underplanting shows
        assert!(fills[0].3 < 200);
    }

    #[test]
    fn furniture_marks_turn_with_the_piece() {
        use crate::catalog::{FurnitureSymbol, furniture};
        for def in furniture() {
            let mut kind = def.kind_at(Point::new(5000., 3000.));
            if let ObjectKind::Furniture { rotation, .. } = &mut kind {
                *rotation = 90.;
            }
            let marks = furniture_marks(&kind, def.symbol);
            if def.symbol == FurnitureSymbol::Other {
                continue;
            }
            assert!(!marks.is_empty(), "{}", def.id);
            let b = kurbo::Shape::bounding_box(&kurbo::BezPath::from_svg(&marks).unwrap());
            let half = (def.depth / 2.0, def.width / 2.0); // turned: depth along x
            assert!(
                b.x0 >= 5000. - half.0 - 1.
                    && b.x1 <= 5000. + half.0 + 1.
                    && b.y0 >= 3000. - half.1 - 1.
                    && b.y1 <= 3000. + half.1 + 1.,
                "{}: {b:?}",
                def.id
            );
        }
    }
}
