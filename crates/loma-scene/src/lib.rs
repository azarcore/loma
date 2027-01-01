#![forbid(unsafe_code)]
//! A garden design as plain 3D geometry: triangle meshes in metres (Y up),
//! plant instances and a starting camera. No graphics library here, so it is
//! tested natively; `loma-3d` draws it.

mod furniture;
mod ground;
mod house;
mod lines;
mod noise;
mod openings;
mod parts;
mod plants;
mod roofs;
mod structures;
mod surfaces;
mod textures;

use kurbo::Rect;
use loma_core::geometry::Point;
use loma_core::model::{
    AreaType, Color, Document, FloorFinish, LinearKind, Object, ObjectKind, StoreyId,
};
use loma_editor::render::default_style;

pub use plants::*;
pub use surfaces::flat_polygon;
pub use textures::{Pattern, Texture, on_surface, pattern, texture};

/// sRGB colour, 0..1 per channel.
pub type Rgba = [f32; 4];

/// What a mesh is, so the viewer can pick a material.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurfaceKind {
    Ground,
    Plot,
    Lawn,
    Bed,
    Paving,
    Gravel,
    Water,
    Area,
    Path,
    Fence,
    Wall,
    Hedge,
    Structure,
    HouseWall,
    /// Wooden boards (and floors of no particular kind).
    Floor,
    FloorTile,
    FloorCarpet,
    /// Stone and concrete.
    FloorStone,
    Stairs,
    Fabric,
    Timber,
    /// Painted wood, china and the like.
    Painted,
    Metal,
    Glass,
    RoofTiles,
    Slate,
    RoofMetal,
    Felt,
}

/// Triangles with one normal per vertex (flat shaded), in metres.
#[derive(Clone, Debug, PartialEq)]
pub struct MeshData {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub indices: Vec<u32>,
    pub color: Rgba,
    pub kind: SurfaceKind,
    /// What `color` is multiplied by at each corner (linear light), or empty.
    pub paint: Vec<[f32; 3]>,
    /// How the texture lies at each corner: where on it (metres), and the
    /// way it runs with its handedness. Empty: as `on_surface` says.
    pub lay: Vec<([f32; 2], [f32; 4])>,
}

/// A plant standing on the ground at its mature size (metres).
#[derive(Clone, Debug, PartialEq)]
pub struct PlantInstance {
    pub position: [f32; 3],
    pub spread: f32,
    pub height: f32,
    pub look: PlantLook,
    /// Which of the three shapes of its kind.
    pub variant: u8,
    /// Which way it faces (radians).
    pub turn: f32,
}

/// Where the orbit camera starts: looking at `target` from `radius` metres away.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraStart {
    pub target: [f32; 3],
    pub radius: f32,
    pub yaw: f32,
    pub pitch: f32,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Scene {
    pub meshes: Vec<MeshData>,
    pub plants: Vec<PlantInstance>,
    /// Leaves on hedges, and grass on lawns.
    pub cover: Vec<Cover>,
    pub camera: Option<CameraStart>,
    /// From the design's middle to its furthest corner, its height included (metres).
    pub reach: f32,
    /// Objects that couldn't be turned into geometry (e.g. self-crossing outlines).
    pub skipped: usize,
}

/// Plan millimetres (x, y-down) to 3D metres (x, `height_m`, z).
pub fn mm_to_world(p: Point, height_m: f64) -> [f32; 3] {
    [
        (p.x / 1000.0) as f32,
        height_m as f32,
        (p.y / 1000.0) as f32,
    ]
}

/// Collects flat-shaded triangles; each triangle is wound so it faces `normal`.
#[derive(Default)]
pub(crate) struct MeshBuilder {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub indices: Vec<u32>,
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn f32s(p: [f64; 3]) -> [f32; 3] {
    p.map(|v| v as f32)
}

impl MeshBuilder {
    pub fn triangle(&mut self, a: [f64; 3], b: [f64; 3], c: [f64; 3], normal: [f64; 3]) {
        let n = cross(sub(b, a), sub(c, a));
        let facing = n[0] * normal[0] + n[1] * normal[1] + n[2] * normal[2];
        let (b, c) = if facing < 0.0 { (c, b) } else { (b, c) };
        let base = self.positions.len() as u32;
        for p in [a, b, c] {
            self.positions.push(f32s(p));
            self.normals.push(f32s(normal));
        }
        self.indices.extend([base, base + 1, base + 2]);
    }

    pub fn quad(&mut self, a: [f64; 3], b: [f64; 3], c: [f64; 3], d: [f64; 3], normal: [f64; 3]) {
        self.triangle(a, b, c, normal);
        self.triangle(a, c, d, normal);
    }

    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }

    pub fn finish(self, kind: SurfaceKind, color: Rgba) -> MeshData {
        MeshData {
            positions: self.positions,
            normals: self.normals,
            indices: self.indices,
            color,
            kind,
            paint: Vec::new(),
            lay: Vec::new(),
        }
    }
}

pub(crate) fn rgba(c: Color) -> Rgba {
    [c.0, c.1, c.2, c.3].map(|v| f32::from(v) / 255.0)
}

/// Each later object sits this much higher, so overlapping surfaces don't flicker.
const LAYER_STEP_M: f64 = 0.001;
/// Flat surfaces (other than the plot) start this far above the ground.
const FLAT_BASE_M: f64 = 0.004;
/// Flat surfaces never rise more than this above their base height.
const MAX_LIFT_M: f64 = 0.03;
/// Raised beds stand this high.
const BED_HEIGHT_M: f64 = 0.12;
/// Plants are never flatter than this (metres).
const MIN_PLANT_HEIGHT_M: f64 = 0.05;
const MIN_CAMERA_RADIUS_M: f64 = 8.0;
const EMPTY_CAMERA_RADIUS_M: f64 = 20.0;
/// Camera tilt above the horizon (radians).
const CAMERA_PITCH: f32 = 0.6;
/// Half the ground shown for an empty design (metres).
const EMPTY_REACH_M: f64 = 10.0;
const PLOT_COLOR: Color = Color(236, 238, 226, 255);

/// Height of a flat surface before the per-object step: the plot at ground
/// level, everything else just above it. What is drawn later sits higher, as in 2D.
fn surface_height(kind: SurfaceKind) -> f64 {
    match kind {
        SurfaceKind::Plot => 0.0,
        _ => FLAT_BASE_M,
    }
}

/// What a surface looks like out of doors (or indoors) when nobody chose its
/// colour. None: it keeps its plan colour.
pub fn natural_color(kind: SurfaceKind) -> Option<Rgba> {
    let [r, g, b] = match kind {
        SurfaceKind::Lawn => [0.32, 0.43, 0.18],
        SurfaceKind::Ground => [0.39, 0.45, 0.27],
        SurfaceKind::Plot => [0.46, 0.49, 0.31],
        SurfaceKind::Bed => [0.33, 0.26, 0.20],
        SurfaceKind::Paving => [0.68, 0.65, 0.60],
        SurfaceKind::Area => [0.68, 0.67, 0.63],
        SurfaceKind::Gravel => [0.72, 0.67, 0.58],
        SurfaceKind::Path => [0.74, 0.66, 0.53],
        SurfaceKind::Water => [0.16, 0.30, 0.33],
        SurfaceKind::Structure => [0.68, 0.51, 0.35],
        SurfaceKind::Fence => [0.66, 0.49, 0.33],
        SurfaceKind::Hedge => [0.24, 0.34, 0.16],
        SurfaceKind::Floor => [0.74, 0.55, 0.37],
        SurfaceKind::FloorTile => [0.76, 0.77, 0.76],
        SurfaceKind::FloorCarpet => [0.72, 0.69, 0.68],
        SurfaceKind::FloorStone => [0.74, 0.73, 0.70],
        SurfaceKind::RoofTiles => [0.47, 0.29, 0.23],
        SurfaceKind::Slate => [0.26, 0.29, 0.33],
        SurfaceKind::RoofMetal => [0.47, 0.50, 0.51],
        SurfaceKind::Felt => [0.25, 0.25, 0.26],
        SurfaceKind::Wall
        | SurfaceKind::HouseWall
        | SurfaceKind::Stairs
        | SurfaceKind::Fabric
        | SurfaceKind::Timber
        | SurfaceKind::Painted
        | SurfaceKind::Metal
        | SurfaceKind::Glass => return None,
    };
    Some([r, g, b, 1.0])
}

fn floor_kind(f: FloorFinish) -> SurfaceKind {
    match f {
        FloorFinish::Wood | FloorFinish::Other => SurfaceKind::Floor,
        FloorFinish::Tile => SurfaceKind::FloorTile,
        FloorFinish::Carpet => SurfaceKind::FloorCarpet,
        FloorFinish::Stone | FloorFinish::Concrete => SurfaceKind::FloorStone,
    }
}

fn area_kind(t: AreaType) -> SurfaceKind {
    match t {
        AreaType::Bed => SurfaceKind::Bed,
        AreaType::Lawn => SurfaceKind::Lawn,
        AreaType::Paving => SurfaceKind::Paving,
        AreaType::Gravel => SurfaceKind::Gravel,
        AreaType::Water => SurfaceKind::Water,
        AreaType::Other => SurfaceKind::Area,
    }
}

/// The fill colour used in 2D (the object's own, else the palette's).
/// The object's own fill colour, else `color` (the plan's ink colours don't apply).
fn own_color(o: &Object, color: Color) -> Rgba {
    rgba(o.style.fill.unwrap_or(color))
}

pub(crate) fn fill_color(o: &Object, fallback: Color) -> Rgba {
    let (fill, stroke) = default_style(&o.kind);
    rgba(
        o.style
            .fill
            .or(fill)
            .or(o.style.stroke)
            .or(stroke)
            .unwrap_or(fallback),
    )
}

/// The colour the person chose for a surface (a line's own colour is its
/// stroke, as in 2D), else what it looks like in nature, else the plan's.
fn surface_color(o: &Object, kind: SurfaceKind) -> Rgba {
    let is_line = matches!(o.kind, ObjectKind::Path { .. } | ObjectKind::Linear { .. });
    let line = o.style.stroke.filter(|_| is_line);
    (o.style.fill.or(line).map(rgba))
        .or(natural_color(kind))
        .unwrap_or_else(|| fill_color(o, PLOT_COLOR))
}

/// Turn a design into 3D geometry. Hidden layers, labels and dimensions are left out.
pub fn build(doc: &Document) -> Scene {
    build_with(doc, Growth::FULL)
}

/// Whether the furniture of a design, all in its own shapes, would be more
/// than `growth` has room for.
fn too_much_furniture(doc: &Document, growth: Growth) -> bool {
    let shown = |o: &&Object| doc.layer(o.layer).is_some_and(|l| l.visible);
    let mut left = growth.furniture_triangles as usize;
    doc.objects.iter().filter(shown).any(|o| {
        let made = furniture::furniture(o, 0.0, false);
        let n: usize = made.iter().map(|m| m.indices.len() / 3).sum();
        let over = n > left;
        left = left.saturating_sub(n);
        over
    })
}

/// `build`, with no more leaves on hedges and grass on lawns than `growth`.
pub fn build_with(doc: &Document, growth: Growth) -> Scene {
    let mut scene = Scene::default();
    let mut bounds: Option<Rect> = None;
    // How many flat surfaces came before: each sits a hair above the last.
    let mut surfaces_so_far = 0usize;
    // Raised beds (outline and top height), so plants in them stand on the soil.
    let mut furnishings = vec![];
    let mut beds: Vec<(loma_core::geometry::Shape, f64)> = Vec::new();
    let mut plants: Vec<&Object> = Vec::new();
    let walls = loma_core::query::house_outlines(doc);
    // where stairs come up through each floor
    let wells: Vec<_> = (doc.storeys.iter())
        .map(|f| (f.id, loma_core::query::stairwells(doc, Some(f.id))))
        .collect();
    let wells_of = |floor: Option<StoreyId>| {
        (wells.iter().find(|(id, _)| Some(*id) == floor)).map_or(&[][..], |(_, w)| w)
    };
    let plain = too_much_furniture(doc, growth);
    for o in &doc.objects {
        if !doc.layer(o.layer).is_some_and(|l| l.visible) {
            continue;
        }
        if matches!(
            o.kind,
            ObjectKind::Label { .. } | ObjectKind::Dimension { .. }
        ) {
            continue;
        }
        let b = loma_editor::objects::object_bounds_in(doc, o);
        bounds = Some(bounds.map_or(b, |a| a.union(b)));
        // the plot is the ground itself: it stays at the bottom, unstacked
        let flat = matches!(o.kind, ObjectKind::Area { .. } | ObjectKind::Path { .. });
        let lift = if flat {
            surfaces_so_far += 1;
            (LAYER_STEP_M * (surfaces_so_far - 1) as f64).min(MAX_LIFT_M)
        } else {
            0.0
        };
        let mut mb = MeshBuilder::default();
        let built = match &o.kind {
            ObjectKind::PlotBoundary { shape } => {
                surfaces::add_top(&mut mb, shape, lift).map(|_| {
                    (
                        SurfaceKind::Plot,
                        natural_color(SurfaceKind::Plot).unwrap_or(rgba(PLOT_COLOR)),
                    )
                })
            }
            ObjectKind::Area { area_type, shape } => {
                let kind = area_kind(*area_type);
                let color = surface_color(o, kind);
                if kind == SurfaceKind::Bed {
                    let top = BED_HEIGHT_M + lift;
                    let made = surfaces::add_prism(&mut mb, shape, 0.0, top).map(|_| (kind, color));
                    if made.is_some() {
                        beds.push((shape.clone(), top));
                    }
                    made
                } else {
                    surfaces::add_top(&mut mb, shape, surface_height(kind) + lift)
                        .map(|_| (kind, color))
                }
            }
            ObjectKind::Path { shape, width } => {
                let y = surface_height(SurfaceKind::Path) + lift;
                lines::add_strip(&mut mb, &lines::line_m(shape), width / 1000.0, y);
                Some((SurfaceKind::Path, surface_color(o, SurfaceKind::Path)))
            }
            ObjectKind::Linear {
                kind,
                shape,
                thickness,
                height,
            } => {
                let surface = match kind {
                    LinearKind::Fence => SurfaceKind::Fence,
                    LinearKind::Wall => SurfaceKind::Wall,
                    LinearKind::Hedge => SurfaceKind::Hedge,
                };
                let joints = *kind != LinearKind::Fence;
                let pts = lines::line_m(shape);
                lines::add_boxes(
                    &mut mb,
                    &pts,
                    thickness / 1000.0,
                    height.max(1.0) / 1000.0,
                    joints,
                );
                if mb.is_empty() {
                    continue; // a line without length: nothing to stand up
                }
                Some((surface, surface_color(o, surface)))
            }
            ObjectKind::Structure {
                footprint, height, ..
            } => {
                if let Some(made) = structures::structure(o) {
                    beds.extend(structures::planting(o));
                    parts::merge(&mut furnishings, made);
                    continue;
                }
                surfaces::add_prism(&mut mb, footprint, 0.0, height.max(1.0) / 1000.0 + lift).map(
                    |_| {
                        (
                            SurfaceKind::Structure,
                            surface_color(o, SurfaceKind::Structure),
                        )
                    },
                )
            }
            ObjectKind::Plant { .. } => {
                plants.push(o); // placed once every bed is known
                continue;
            }
            ObjectKind::Label { .. } | ObjectKind::Dimension { .. } | ObjectKind::Sensor { .. } => {
                continue;
            }
            ObjectKind::Wall { .. } => {
                if let Some(joined) = walls.get(&o.id) {
                    house::add_wall(&mut mb, doc, o, joined);
                    let floors = house::add_doorway_floors(doc, o, joined);
                    scene.meshes.extend(floors);
                    parts::merge(&mut furnishings, openings::openings(doc, o));
                }
                Some((SurfaceKind::HouseWall, own_color(o, house::WALL_COLOR)))
            }
            ObjectKind::Room { floor, .. } => {
                let made = house::add_floor(&mut mb, doc, o, wells_of(o.storey));
                if made.is_some() && mb.is_empty() {
                    continue; // open all over
                }
                let kind = floor_kind(*floor);
                made.map(|_| (kind, surface_color(o, kind)))
            }
            ObjectKind::Stairs { .. } => {
                let tread = o.style.fill.map_or(furniture::OAK, rgba);
                let level = doc.level(o.storey) / 1000.0;
                let plan = loma_core::query::stairs_of(doc, o);
                let made = plan.map(|p| house::stairs(&p, level, tread));
                match made {
                    Some(made) if !made.is_empty() => {
                        scene.meshes.extend(made);
                        continue;
                    }
                    _ => None,
                }
            }
            ObjectKind::Furniture { .. } => {
                let level = doc.level(o.storey) / 1000.0;
                let made = furniture::furniture(o, level, plain);
                if !made.is_empty() {
                    parts::merge(&mut furnishings, made);
                    continue;
                }
                None
            }
            // cut into their walls; put on together when all else stands
            ObjectKind::Opening { .. } | ObjectKind::Roof { .. } => continue,
        };
        match built {
            Some((kind, color)) if !mb.is_empty() => scene.meshes.push(mb.finish(kind, color)),
            _ => scene.skipped += 1,
        }
    }
    scene.meshes.extend(furnishings);
    let roofs = loma_core::query::shown_roofs(doc);
    scene.meshes.extend(roofs::roofs(doc, &roofs));
    scene.cover = plants::cover(&scene.meshes, growth);
    for m in &mut scene.meshes {
        if m.kind == SurfaceKind::Hedge {
            m.paint = vec![[plants::BEHIND; 3]; m.positions.len()];
        }
    }
    for o in plants {
        let ObjectKind::Plant {
            position,
            spread,
            height,
            category,
            symbol,
            catalog_id,
        } = &o.kind
        else {
            continue;
        };
        // stand on the highest raised bed it is planted in, else on the ground
        let ground_y = beds
            .iter()
            .filter(|(shape, _)| shape.contains(*position))
            .map(|(_, top)| *top)
            .fold(0.0, f64::max);
        let flower = loma_editor::catalog::flower_colour(catalog_id.as_deref(), *category);
        let mut look = plant_look(*category, *symbol, flower, o.style.fill);
        // which one it is depends on where it stands, so it never changes
        let place = (position.x.round() as i32, position.y.round() as i32);
        let chance = |seed| noise::hash(place.0, place.1, seed);
        let variant = ((chance(90) * 3.0) as u8).min(2);
        if look.leaf == plants::natural_leaf(look.foliage) {
            let shade = 0.92 + 0.08 * f32::from(variant);
            (look.leaf[..3].iter_mut()).for_each(|c| *c = (*c * shade).min(1.0));
        }
        scene.plants.push(PlantInstance {
            position: mm_to_world(*position, ground_y),
            spread: (spread.max(1.0) / 1000.0) as f32,
            height: (height / 1000.0).max(MIN_PLANT_HEIGHT_M) as f32,
            look,
            variant,
            turn: chance(91) * std::f32::consts::TAU,
        });
    }
    let framed = bounds
        .map(|b| Rect::new(b.x0 / 1000.0, b.y0 / 1000.0, b.x1 / 1000.0, b.y1 / 1000.0))
        .filter(|r| [r.x0, r.y0, r.x1, r.y1].iter().all(|v| v.is_finite()));
    scene.reach = framed.map_or(EMPTY_REACH_M as f32, |r| reach(&scene, r));
    let e = EMPTY_REACH_M;
    let land = framed.unwrap_or(Rect::new(-e, -e, e, e));
    scene.meshes.insert(0, ground::mesh(land));
    let top = doc.storeys.last().map(|s| Some(s.id));
    let tall = top.map_or(0.0, |top| doc.level(top) + doc.ceiling(top));
    let tall = roofs.iter().map(|r| r.top).fold(tall, f64::max);
    scene.camera = Some(camera(bounds, tall));
    scene
}

/// Looking at the middle of the design from the bottom of the plan, far enough
/// back to see all of it. `tall` is the height (mm) of a house with floors
/// above the ground or a roof, else 0.
fn camera(bounds: Option<Rect>, tall: f64) -> CameraStart {
    let framed = bounds.filter(|b| [b.x0, b.y0, b.x1, b.y1].iter().all(|v| v.is_finite()));
    let (target, radius) = match framed {
        Some(b) => {
            let c = b.center();
            let diagonal = (b.width().hypot(b.height())) / 1000.0;
            let tall = tall / 1000.0;
            let back = if tall > 0.0 {
                // the ball round it all just fits a view 45 degrees high
                diagonal.hypot(tall) / 2.0 / 22.5_f64.to_radians().sin()
            } else {
                1.2 * diagonal
            };
            (
                [
                    (c.x / 1000.0) as f32,
                    (tall / 2.0) as f32,
                    (c.y / 1000.0) as f32,
                ],
                back.max(MIN_CAMERA_RADIUS_M),
            )
        }
        None => ([0.0; 3], EMPTY_CAMERA_RADIUS_M),
    };
    CameraStart {
        target,
        radius: radius as f32,
        yaw: 0.0,
        pitch: CAMERA_PITCH,
    }
}

/// From the middle of the design's outline `r` (metres) to its furthest corner.
fn reach(scene: &Scene, r: Rect) -> f32 {
    let corners = scene.meshes.iter().flat_map(|m| &m.positions);
    let tops = corners.map(|p| p[1]);
    let plants = scene.plants.iter().map(|p| p.position[1] + p.height);
    let top = tops.chain(plants).fold(0.0, f32::max);
    ((r.width().hypot(r.height()) / 2.0) as f32).hypot(top)
}

#[cfg(test)]
pub(crate) mod test_util {
    use loma_core::command::Command;
    use loma_core::geometry::{Point, Shape};
    use loma_core::model::*;

    pub fn doc_with(kinds: Vec<ObjectKind>) -> Document {
        let mut d = Document::new("g", 0);
        let l = d.layers[0].id;
        for (i, k) in kinds.into_iter().enumerate() {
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

    pub fn plant_at(x: f64, y: f64, spread: f64) -> ObjectKind {
        ObjectKind::Plant {
            position: Point::new(x, y),
            spread,
            height: 500.,
            symbol: PlantSymbol::Round,
            category: PlantCategory::Shrub,
            catalog_id: None,
        }
    }

    pub fn lawn_rect() -> ObjectKind {
        ObjectKind::Area {
            area_type: AreaType::Lawn,
            shape: Shape::rect(Point::ZERO, 4000., 3000.),
        }
    }

    /// One of every object kind (copy of loma_editor's test sample).
    pub fn all_kinds_sample() -> Vec<ObjectKind> {
        let line = Shape::polyline(&[Point::ZERO, Point::new(1000., 0.)], false);
        vec![
            ObjectKind::PlotBoundary {
                shape: Shape::rect(Point::ZERO, 10_000., 10_000.),
            },
            lawn_rect(),
            ObjectKind::Path {
                shape: line.clone(),
                width: 900.,
            },
            ObjectKind::Linear {
                kind: LinearKind::Hedge,
                shape: line,
                thickness: 600.,
                height: 1500.,
            },
            ObjectKind::Structure {
                kind: StructureKind::Shed,
                footprint: Shape::rect(Point::ZERO, 2000., 1500.),
                height: 2200.,
            },
            plant_at(100., 100., 600.),
            ObjectKind::Label {
                position: Point::ZERO,
                text: "Hi".into(),
                size: 300.,
            },
            ObjectKind::Dimension {
                from: Point::ZERO,
                to: Point::new(1000., 0.),
                offset: 500.,
            },
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::*;
    use loma_core::geometry::{Point, Shape};
    use loma_core::model::{AreaType, LinearKind, ObjectKind, StructureKind};

    pub(crate) fn tri_area(m: &MeshData) -> f64 {
        m.indices
            .chunks(3)
            .map(|t| {
                let [a, b, c] = [t[0], t[1], t[2]].map(|i| m.positions[i as usize]);
                (((b[0] - a[0]) * (c[2] - a[2]) - (c[0] - a[0]) * (b[2] - a[2])) as f64 / 2.0).abs()
            })
            .sum()
    }

    #[test]
    fn plan_maps_to_metres_with_y_up() {
        assert_eq!(mm_to_world(Point::new(4000., 3000.), 0.5), [4.0, 0.5, 3.0]);
    }

    #[test]
    fn lawn_becomes_a_flat_surface_of_the_same_area() {
        let s = build(&doc_with(vec![lawn_rect()]));
        let lawn = s
            .meshes
            .iter()
            .find(|m| m.kind == SurfaceKind::Lawn)
            .unwrap();
        assert!((tri_area(lawn) - 12.0).abs() < 1e-3);
        assert!(lawn.positions.iter().all(|p| (p[1] - 0.004).abs() < 1e-3));
        assert!(lawn.normals.iter().all(|n| *n == [0.0, 1.0, 0.0]));
        assert!(s.meshes.iter().any(|m| m.kind == SurfaceKind::Ground));
    }

    #[test]
    fn upward_triangles_wind_the_same_way() {
        // front faces must point up whichever way the outline was drawn
        let cw = Shape::polyline(
            &[
                Point::ZERO,
                Point::new(1000., 0.),
                Point::new(1000., 1000.),
                Point::new(0., 1000.),
            ],
            true,
        );
        let ccw = Shape::polyline(
            &[
                Point::ZERO,
                Point::new(0., 1000.),
                Point::new(1000., 1000.),
                Point::new(1000., 0.),
            ],
            true,
        );
        for shape in [cw, ccw] {
            let (pos, idx) = flat_polygon(&shape, 0.0).unwrap();
            for t in idx.chunks(3) {
                let [a, b, c] = [t[0], t[1], t[2]].map(|i| pos[i as usize]);
                // y component of (b - a) × (c - a) is positive for counter-clockwise seen from above
                let ny = (b[2] - a[2]) * (c[0] - a[0]) - (b[0] - a[0]) * (c[2] - a[2]);
                assert!(ny > 0.0);
            }
        }
    }

    #[test]
    fn round_lawn_keeps_its_area() {
        let s = build(&doc_with(vec![ObjectKind::Area {
            area_type: AreaType::Lawn,
            shape: Shape::circle(Point::ZERO, 2000.),
        }]));
        let lawn = s
            .meshes
            .iter()
            .find(|m| m.kind == SurfaceKind::Lawn)
            .unwrap();
        // flattening to 20 mm cuts a sliver off every curve: ~1% of a 2 m circle
        assert!((tri_area(lawn) - std::f64::consts::PI * 4.0).abs() < 0.2);
    }

    #[test]
    fn beds_are_raised() {
        let s = build(&doc_with(vec![ObjectKind::Area {
            area_type: AreaType::Bed,
            shape: Shape::rect(Point::ZERO, 2000., 1000.),
        }]));
        let bed = s
            .meshes
            .iter()
            .find(|m| m.kind == SurfaceKind::Bed)
            .unwrap();
        let top = bed.positions.iter().map(|p| p[1]).fold(f32::MIN, f32::max);
        assert!((top - 0.12).abs() < 0.01);
    }

    #[test]
    fn shapes_that_cant_be_filled_are_skipped_not_fatal() {
        let bowtie = Shape::polyline(
            &[
                Point::ZERO,
                Point::new(1000., 1000.),
                Point::new(1000., 0.),
                Point::new(0., 1000.),
            ],
            true,
        );
        let sliver = Shape::polyline(
            &[Point::ZERO, Point::new(1000., 0.), Point::new(2000., 0.)],
            true,
        );
        let two = Shape::polyline(&[Point::ZERO, Point::new(1000., 0.)], true);
        let s = build(&doc_with(vec![
            ObjectKind::Area {
                area_type: AreaType::Lawn,
                shape: bowtie,
            },
            ObjectKind::Area {
                area_type: AreaType::Paving,
                shape: sliver,
            },
            ObjectKind::Area {
                area_type: AreaType::Water,
                shape: two,
            },
            ObjectKind::Area {
                area_type: AreaType::Lawn,
                shape: Shape::rect(Point::new(5000., 0.), 1000., 1000.),
            },
        ]));
        assert_eq!(s.skipped, 3);
        assert_eq!(
            s.meshes
                .iter()
                .filter(|m| m.kind == SurfaceKind::Lawn)
                .count(),
            1
        );
    }

    #[test]
    fn hidden_layers_and_annotations_are_left_out() {
        let mut d = doc_with(vec![
            lawn_rect(),
            ObjectKind::Label {
                position: Point::ZERO,
                text: "x".into(),
                size: 300.,
            },
        ]);
        d.layers[0].visible = false;
        assert!(
            build(&d)
                .meshes
                .iter()
                .all(|m| m.kind == SurfaceKind::Ground)
        );
    }

    #[test]
    fn plot_sits_on_the_ground_and_later_objects_draw_on_top() {
        let s = build(&doc_with(vec![
            ObjectKind::PlotBoundary {
                shape: Shape::rect(Point::ZERO, 10_000., 10_000.),
            },
            lawn_rect(),
            lawn_rect(),
        ]));
        let plot = s
            .meshes
            .iter()
            .find(|m| m.kind == SurfaceKind::Plot)
            .unwrap();
        assert!(plot.positions.iter().all(|p| p[1].abs() < 1e-3));
        let lawns: Vec<f32> = s
            .meshes
            .iter()
            .filter(|m| m.kind == SurfaceKind::Lawn)
            .map(|m| m.positions[0][1])
            .collect();
        assert!(lawns[1] > lawns[0]);
        let ground = s
            .meshes
            .iter()
            .find(|m| m.kind == SurfaceKind::Ground)
            .unwrap();
        let min_x = ground
            .positions
            .iter()
            .map(|p| p[0])
            .fold(f32::MAX, f32::min);
        assert!(min_x <= -10.0 + 1e-3); // 10 m beyond the plot
    }

    #[test]
    fn paths_are_strips_of_their_width() {
        let s = build(&doc_with(vec![ObjectKind::Path {
            shape: Shape::polyline(&[Point::ZERO, Point::new(5000., 0.)], false),
            width: 1000.,
        }]));
        let p = s
            .meshes
            .iter()
            .find(|m| m.kind == SurfaceKind::Path)
            .unwrap();
        let zs: Vec<f32> = p.positions.iter().map(|v| v[2]).collect();
        assert!((zs.iter().cloned().fold(f32::MIN, f32::max) - 0.5).abs() < 1e-3);
        assert!((zs.iter().cloned().fold(f32::MAX, f32::min) + 0.5).abs() < 1e-3);
        assert!(p.normals.iter().all(|n| *n == [0.0, 1.0, 0.0]));
    }

    #[test]
    fn walls_stand_to_their_height() {
        let s = build(&doc_with(vec![ObjectKind::Linear {
            kind: LinearKind::Wall,
            shape: Shape::polyline(
                &[Point::ZERO, Point::new(3000., 0.), Point::new(3000., 2000.)],
                false,
            ),
            thickness: 200.,
            height: 1800.,
        }]));
        let w = s
            .meshes
            .iter()
            .find(|m| m.kind == SurfaceKind::Wall)
            .unwrap();
        let top = w.positions.iter().map(|p| p[1]).fold(f32::MIN, f32::max);
        assert!((top - 1.8).abs() < 1e-4);
        assert!(w.positions.iter().all(|p| p[1] >= -1e-6));
        assert_eq!(w.indices.len() % 3, 0);
        // the wall is 0.2 m thick around the line
        let max_z_first_leg = w
            .positions
            .iter()
            .filter(|p| p[0] < 2.5)
            .map(|p| p[2])
            .fold(f32::MIN, f32::max);
        assert!((max_z_first_leg - 0.1).abs() < 1e-3);
    }

    #[test]
    fn sheds_are_solid_to_their_height() {
        let s = build(&doc_with(vec![ObjectKind::Structure {
            kind: StructureKind::Shed,
            footprint: Shape::rect(Point::ZERO, 2000., 1500.),
            height: 2200.,
        }]));
        let shed = s
            .meshes
            .iter()
            .find(|m| m.kind == SurfaceKind::Structure)
            .unwrap();
        let roof = s.meshes.iter().find(|m| m.kind == SurfaceKind::Painted);
        let tops = roof.unwrap().positions.iter().map(|p| p[1]);
        assert!((tops.fold(0., f32::max) - 2.2).abs() < 1e-4);
        assert!(shed.normals.iter().any(|n| n[0].abs() > 0.99)); // has side walls
    }

    #[test]
    fn side_walls_face_outwards() {
        let s = build(&doc_with(vec![ObjectKind::Structure {
            kind: StructureKind::Shed,
            footprint: Shape::rect(Point::ZERO, 2000., 2000.),
            height: 2000.,
        }]));
        let shed = s
            .meshes
            .iter()
            .find(|m| m.kind == SurfaceKind::Structure)
            .unwrap();
        for (p, n) in shed.positions.iter().zip(&shed.normals) {
            if n[1] == 0.0 {
                // centre is (1, 1): an outward normal points away from it
                assert!((p[0] - 1.0) * n[0] + (p[2] - 1.0) * n[2] > 0.0);
            }
        }
    }

    #[test]
    fn plants_keep_their_mature_size() {
        let s = build(&doc_with(vec![plant_at(2000., 1000., 600.)]));
        assert_eq!(s.plants.len(), 1);
        assert_eq!(s.plants[0].position, [2.0, 0.0, 1.0]);
        assert!((s.plants[0].spread - 0.6).abs() < 1e-6);
        assert!((s.plants[0].height - 0.5).abs() < 1e-6);
        assert_eq!(s.plants[0].look.leaf[3], 1.0);
    }

    #[test]
    fn the_same_design_gives_the_same_plants() {
        let d = doc_with(all_kinds_sample());
        assert_eq!(build(&d), build(&d));
    }

    #[test]
    fn neighbours_differ() {
        let row = (0..10).map(|i| plant_at(f64::from(i) * 1000., 0., 900.));
        let s = build(&doc_with(row.collect()));
        let distinct = |mut v: Vec<i32>| {
            v.sort();
            v.dedup();
            v.len()
        };
        assert!(distinct(s.plants.iter().map(|p| p.variant.into()).collect()) >= 2);
        let turns = s.plants.iter().map(|p| (p.turn * 100.0) as i32);
        assert!(distinct(turns.collect()) >= 5);
    }

    #[test]
    fn camera_frames_the_garden_and_an_empty_design() {
        let s = build(&doc_with(vec![lawn_rect()])); // 4 × 3 m at the origin
        let c = s.camera.unwrap();
        assert_eq!(c.target, [2.0, 0.0, 1.5]);
        assert!(c.radius >= 8.0 && c.radius.is_finite());
        let empty = build(&doc_with(vec![]));
        let c = empty.camera.unwrap();
        assert!(c.radius.is_finite() && c.target.iter().all(|v| v.is_finite()));
        assert!(empty.meshes.iter().any(|m| m.kind == SurfaceKind::Ground));
    }

    #[test]
    fn every_mesh_is_well_formed() {
        let s = build(&doc_with(all_kinds_sample()));
        assert_eq!(s.skipped, 0);
        for kind in [
            SurfaceKind::Plot,
            SurfaceKind::Lawn,
            SurfaceKind::Path,
            SurfaceKind::Hedge,
            SurfaceKind::Structure,
        ] {
            assert!(s.meshes.iter().any(|m| m.kind == kind), "{kind:?}");
        }
        for m in &s.meshes {
            assert_eq!(m.positions.len(), m.normals.len());
            assert!(m.indices.iter().all(|i| (*i as usize) < m.positions.len()));
            assert!(m.positions.iter().flatten().all(|v| v.is_finite()));
        }
    }

    #[test]
    fn degenerate_lines_dont_break_anything() {
        let one_point = Shape::polyline(&[Point::new(1000., 1000.)], false);
        let s = build(&doc_with(vec![
            ObjectKind::Path {
                shape: one_point.clone(),
                width: 900.,
            },
            ObjectKind::Linear {
                kind: LinearKind::Fence,
                shape: one_point,
                thickness: 50.,
                height: 1800.,
            },
            ObjectKind::Linear {
                kind: LinearKind::Hedge,
                shape: Shape::polyline(&[Point::ZERO, Point::ZERO, Point::new(1000., 0.)], false),
                thickness: 600.,
                height: 1500.,
            },
        ]));
        for m in &s.meshes {
            assert!(m.positions.iter().flatten().all(|v| v.is_finite()));
        }
        assert!(s.meshes.iter().any(|m| m.kind == SurfaceKind::Hedge));
    }

    #[test]
    fn many_plants_dont_lift_later_surfaces() {
        let mut kinds: Vec<ObjectKind> = (0..400)
            .map(|i| plant_at(i as f64 * 10., 0., 300.))
            .collect();
        kinds.push(lawn_rect());
        let s = build(&doc_with(kinds));
        let lawn = s
            .meshes
            .iter()
            .find(|m| m.kind == SurfaceKind::Lawn)
            .unwrap();
        assert!(
            lawn.positions[0][1] < 0.01,
            "lawn at {}",
            lawn.positions[0][1]
        );
    }

    #[test]
    fn surface_lift_is_capped() {
        let kinds: Vec<ObjectKind> = (0..1000).map(|_| lawn_rect()).collect();
        let s = build(&doc_with(kinds));
        let top = s
            .meshes
            .iter()
            .flat_map(|m| m.positions.iter().map(|p| p[1]))
            .fold(f32::MIN, f32::max);
        assert!(top < 0.04, "surfaces reach {top}");
    }

    #[test]
    fn plants_in_a_raised_bed_stand_on_it() {
        let s = build(&doc_with(vec![
            plant_at(1000., 500., 300.), // listed before the bed it sits in
            ObjectKind::Area {
                area_type: AreaType::Bed,
                shape: Shape::rect(Point::ZERO, 2000., 1000.),
            },
            plant_at(5000., 500., 300.), // outside it
        ]));
        let bed_top = s
            .meshes
            .iter()
            .find(|m| m.kind == SurfaceKind::Bed)
            .unwrap()
            .positions
            .iter()
            .map(|p| p[1])
            .fold(f32::MIN, f32::max);
        assert!((s.plants[0].position[1] - bed_top).abs() < 1e-6);
        assert_eq!(s.plants[1].position[1], 0.0);
    }

    #[test]
    fn open_or_broken_outlines_are_not_filled() {
        let open = Shape::polyline(
            &[Point::ZERO, Point::new(2000., 0.), Point::new(0., 2000.)],
            false,
        );
        let mut broken = Shape::rect(Point::ZERO, 2000., 2000.);
        broken.segments[1] = loma_core::geometry::Segment::Line {
            to: Point::new(f64::NAN, 2000.),
        };
        let mut d = doc_with(vec![ObjectKind::Area {
            area_type: AreaType::Lawn,
            shape: open,
        }]);
        // commands refuse non-finite shapes, but a hand-edited file could still carry one
        let layer = d.layers[0].id;
        d.objects.push(loma_core::model::Object::new(
            "broken",
            ObjectKind::Area {
                area_type: AreaType::Lawn,
                shape: broken,
            },
            layer,
        ));
        let s = build(&d);
        assert_eq!(s.skipped, 2);
        assert!(s.meshes.iter().all(|m| m.kind != SurfaceKind::Lawn));
    }

    #[test]
    fn later_surfaces_sit_on_top_like_in_2d() {
        // a pond drawn on paving, and paving laid over a lawn
        let s = build(&doc_with(vec![
            ObjectKind::Area {
                area_type: AreaType::Paving,
                shape: Shape::rect(Point::ZERO, 4000., 4000.),
            },
            ObjectKind::Area {
                area_type: AreaType::Water,
                shape: Shape::circle(Point::new(2000., 2000.), 600.),
            },
            lawn_rect(),
            ObjectKind::Area {
                area_type: AreaType::Paving,
                shape: Shape::rect(Point::new(1000., 1000.), 1000., 1000.),
            },
        ]));
        let y = |kind: SurfaceKind, nth: usize| {
            s.meshes
                .iter()
                .filter(|m| m.kind == kind)
                .nth(nth)
                .unwrap()
                .positions[0][1]
        };
        assert!(y(SurfaceKind::Water, 0) > y(SurfaceKind::Paving, 0));
        assert!(y(SurfaceKind::Paving, 1) > y(SurfaceKind::Lawn, 0));
        // far enough apart not to flicker when seen from a distance
        assert!(y(SurfaceKind::Water, 0) - y(SurfaceKind::Paving, 0) >= 0.001 - 1e-6);
    }

    #[test]
    fn the_plot_stays_underneath_whatever_order_it_was_drawn_in() {
        let mut kinds: Vec<ObjectKind> = (0..10).map(|_| lawn_rect()).collect();
        kinds.push(ObjectKind::PlotBoundary {
            shape: Shape::rect(Point::ZERO, 10_000., 10_000.),
        });
        let s = build(&doc_with(kinds));
        let plot = s
            .meshes
            .iter()
            .find(|m| m.kind == SurfaceKind::Plot)
            .unwrap()
            .positions[0][1];
        let lowest_lawn = s
            .meshes
            .iter()
            .filter(|m| m.kind == SurfaceKind::Lawn)
            .map(|m| m.positions[0][1])
            .fold(f32::MAX, f32::min);
        assert!(plot < lowest_lawn, "plot {plot} vs lawn {lowest_lawn}");
    }

    #[test]
    fn small_round_ponds_are_kept() {
        let s = build(&doc_with(vec![ObjectKind::Area {
            area_type: AreaType::Water,
            shape: Shape::circle(Point::ZERO, 600.),
        }]));
        assert_eq!(s.skipped, 0);
        assert!(s.meshes.iter().any(|m| m.kind == SurfaceKind::Water));
    }

    #[test]
    fn every_template_builds_in_3d() {
        use loma_editor::templates::{instantiate, templates};
        for t in templates() {
            let s = build(&instantiate(t.id, t.name, 0));
            assert_eq!(s.skipped, 0, "{}", t.name);
            assert!(!s.plants.is_empty(), "{}", t.name);
        }
    }

    /// The only mesh of `kind` when the design has just this object.
    fn alone(kind: ObjectKind, style: loma_core::model::Style, want: SurfaceKind) -> MeshData {
        let mut d = doc_with(vec![kind]);
        d.objects[0].style = style;
        let found = build(&d).meshes.into_iter().find(|m| m.kind == want);
        found.unwrap_or_else(|| panic!("no {want:?}"))
    }

    fn filled(c: Color) -> loma_core::model::Style {
        loma_core::model::Style {
            fill: Some(c),
            ..Default::default()
        }
    }

    fn room(floor: FloorFinish) -> ObjectKind {
        ObjectKind::Room {
            shape: Shape::rect(Point::ZERO, 4000.0, 3000.0),
            holes: vec![],
            floor,
            height: 2500.0,
            seed: None,
        }
    }

    #[test]
    fn areas_without_their_own_colour_look_natural() {
        let lawn = alone(lawn_rect(), Default::default(), SurfaceKind::Lawn);
        assert_eq!(Some(lawn.color), natural_color(SurfaceKind::Lawn));
        assert_eq!(natural_color(SurfaceKind::HouseWall), None);
    }

    #[test]
    fn a_colour_the_person_chose_is_kept() {
        let red = Color(200, 30, 30, 255);
        let lawn = alone(lawn_rect(), filled(red), SurfaceKind::Lawn);
        assert_eq!(lawn.color, rgba(red));
        let floor = alone(room(FloorFinish::Tile), filled(red), SurfaceKind::FloorTile);
        assert_eq!(floor.color, rgba(red));
        let path = ObjectKind::Path {
            shape: Shape::polyline(&[Point::ZERO, Point::new(3000.0, 0.0)], false),
            width: 800.0,
        };
        let stroke = loma_core::model::Style {
            stroke: Some(red),
            ..Default::default()
        };
        assert_eq!(
            alone(path, stroke.clone(), SurfaceKind::Path).color,
            rgba(red)
        );
        // a room's outline isn't its floor
        let floor = alone(room(FloorFinish::Tile), stroke, SurfaceKind::FloorTile);
        assert_eq!(Some(floor.color), natural_color(SurfaceKind::FloorTile));
    }

    #[test]
    fn each_floor_finish_has_its_kind() {
        for (finish, kind) in [
            (FloorFinish::Wood, SurfaceKind::Floor),
            (FloorFinish::Other, SurfaceKind::Floor),
            (FloorFinish::Tile, SurfaceKind::FloorTile),
            (FloorFinish::Carpet, SurfaceKind::FloorCarpet),
            (FloorFinish::Stone, SurfaceKind::FloorStone),
            (FloorFinish::Concrete, SurfaceKind::FloorStone),
        ] {
            let m = alone(room(finish), Default::default(), kind);
            assert_eq!(Some(m.color), natural_color(kind), "{finish:?}");
        }
    }

    #[test]
    fn the_ground_reaches_the_horizon() {
        for (w, h) in [
            (10_000.0, 6_000.0),
            (200_000.0, 200_000.0),
            (2_000.0, 90_000.0),
        ] {
            let d = doc_with(vec![ObjectKind::PlotBoundary {
                shape: Shape::rect(Point::ZERO, w, h),
            }]);
            let s = build(&d);
            let g = &s.meshes[0];
            assert_eq!(g.kind, SurfaceKind::Ground);
            assert!(g.positions.len() < 6_000, "{} corners", g.positions.len());
            assert_eq!(g.paint.len(), g.positions.len());
            assert!(g.positions.iter().all(|p| p[1] == -0.01));
            for axis in [0, 2] {
                let far = [w, 0.0, h][axis] as f32 / 1000.0;
                let at = g.positions.iter().map(|p| p[axis]);
                assert!(at.clone().fold(f32::MAX, f32::min) <= -1300.0);
                assert!(at.fold(f32::MIN, f32::max) >= far + 1300.0);
            }
            let plot = s
                .meshes
                .iter()
                .find(|m| m.kind == SurfaceKind::Plot)
                .unwrap();
            assert!(plot.positions[0][1] > -0.01 && plot.paint.is_empty());
        }
    }

    #[test]
    fn the_grounds_shade_never_repeats_nearby() {
        let at: Vec<(f64, f64)> = (0..2500)
            .map(|i| {
                (
                    f64::from(i % 50) * 2.0 - 45.0,
                    f64::from(i / 50) * 2.0 - 47.0,
                )
            })
            .collect();
        assert!(
            at.iter()
                .all(|&(x, z)| (0.85..=1.10).contains(&ground::shade(x, z)))
        );
        for shift in 5..=50 {
            let by = f64::from(shift);
            for (dx, dz) in [(by, 0.0), (0.0, by), (by, by)] {
                let moved = |&(x, z): &(f64, f64)| {
                    (ground::shade(x, z) - ground::shade(x + dx, z + dz)).abs()
                };
                let change = at.iter().map(moved).sum::<f32>() / at.len() as f32;
                assert!(change > 0.01, "{shift} m: {change}");
            }
        }
    }

    #[test]
    fn reach_covers_the_whole_design() {
        let plot = |w, h| ObjectKind::PlotBoundary {
            shape: Shape::rect(Point::new(5000.0, 0.0), w, h),
        };
        assert!((build(&doc_with(vec![plot(3000.0, 4000.0)])).reach - 2.5).abs() < 1e-3);
        // a 4.5 m tree on it counts too
        let tree = build(&doc_with(vec![
            plot(3000.0, 4000.0),
            plant_at(6500.0, 2000.0, 1000.0),
        ]));
        assert!(tree.reach > 2.5);
        assert_eq!(build(&Document::new("g", 0)).reach, 10.0);
    }

    #[test]
    fn too_much_furniture_is_plain() {
        let sofas = |n: usize| {
            let sofa = loma_editor::catalog::furniture_def("sofa-3").unwrap();
            let at = |i: usize| Point::new(3000. * (i % 50) as f64, 2000. * (i / 50) as f64);
            doc_with((0..n).map(|i| sofa.kind_at(at(i))).collect())
        };
        let triangles = |d: &loma_core::model::Document, growth| {
            let s = build_with(d, growth);
            let all = s.meshes.iter().filter(|m| m.kind != SurfaceKind::Ground);
            all.map(|m| m.indices.len() / 3).sum::<usize>()
        };
        let few = triangles(&sofas(100), Growth::FULL);
        assert!(few > 100 * 100 && few < 300_000, "{few}");
        // all alike: 2,000 blocks
        assert_eq!(triangles(&sofas(2000), Growth::FULL), 2000 * 12);
        assert_eq!(triangles(&sofas(500), Growth::LIGHT), 500 * 12);
        // hidden pieces don't count
        let mut d = sofas(2000);
        let hidden = loma_core::model::Layer {
            id: loma_core::model::LayerId::new(),
            visible: false,
            ..d.layers[0].clone()
        };
        d.objects
            .iter_mut()
            .skip(100)
            .for_each(|o| o.layer = hidden.id);
        d.layers.push(hidden);
        assert_eq!(triangles(&d, Growth::FULL), few);
    }
}
