//! The sun map: how many hours of direct sun each spot of the garden gets.
//!
//! Everything that can cast a shadow becomes a simple solid, shaped as the
//! 3D view draws it: structures and wall/fence/hedge segments are upright
//! prisms, plants are round or conical crowns. A spot on the ground is in
//! shadow when the line from it towards the sun passes through any of them.
//! All lengths in millimetres; plan coordinates (y grows down the plan).

use kurbo::{Point, Rect, Vec2};
use loma_core::date::Date;
use loma_core::geometry::RoofPlan;
use loma_core::model::{Document, GeoPoint, LinearKind, ObjectKind, PlantCategory, PlantSymbol};
use loma_core::sun::sun_position;

/// Shadows longer than this (very low sun) are cut short.
const MAX_SHADOW: f64 = 100_000.0;

/// Something that casts a shadow.
#[derive(Clone, Debug, PartialEq)]
pub enum Caster {
    /// An upright prism from `bottom` to `height` above the ground.
    Prism {
        footprint: Vec<Point>,
        bottom: f64,
        height: f64,
    },
    /// A plant's crown: a spheroid, or a cone with its point at `top`.
    Crown {
        centre: Point,
        radius: f64,
        bottom: f64,
        top: f64,
        cone: bool,
    },
    /// Anything convex: where `a·x + b·y + c·up ≤ d` for every plane.
    Solid {
        planes: Vec<[f64; 4]>,
        /// Round it on the plan, and how high it reaches.
        outline: Vec<Point>,
        top: f64,
    },
}

/// Where the sun is: a bearing on the plan (degrees clockwise from the top
/// of the plan) and its height above the horizon in degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SunDir {
    pub bearing: f64,
    pub altitude: f64,
}

impl SunDir {
    /// The unit direction on the plan towards the sun (y down the plan).
    fn toward(self) -> Vec2 {
        let b = self.bearing.to_radians();
        Vec2::new(b.sin(), -b.cos())
    }

    /// Ground distance per unit of height (cot of the altitude), capped.
    fn reach(self, height: f64) -> f64 {
        let t = self.altitude.to_radians().tan();
        if height <= 0.0 {
            0.0
        } else if t <= 0.0 {
            MAX_SHADOW
        } else {
            (height / t).min(MAX_SHADOW)
        }
    }
}

/// A box for one segment of a wall, fence or hedge.
fn segment_box(a: Point, b: Point, thickness: f64) -> Option<Vec<Point>> {
    let d = b - a;
    let len = d.hypot();
    if len < 1e-6 {
        return None;
    }
    let n = Vec2::new(-d.y, d.x) * (thickness.max(1.0) / 2.0 / len);
    Some(vec![a + n, b + n, b - n, a - n])
}

/// A piece of roof, from the height of its lowest eaves up to its slopes.
fn solid(roof: &RoofPlan) -> Caster {
    let eaves = || roof.eaves.iter();
    let low = eaves()
        .filter_map(|p| roof.up_at(*p))
        .fold(roof.top, f64::min);
    let mut planes = vec![[0., 0., -1., -low]];
    for f in &roof.faces {
        // up ≤ at(p)
        let (r, d) = (f.plane.rise, f.plane.at(Point::ZERO));
        planes.push([-r.x, -r.y, 1., d]);
    }
    for (a, b) in eaves().zip(eaves().cycle().skip(1)) {
        let out = Vec2::new(b.y - a.y, a.x - b.x);
        planes.push([out.x, out.y, 0., out.dot(a.to_vec2())]);
    }
    Caster::Solid {
        planes,
        outline: roof.eaves.clone(),
        top: roof.top,
    }
}

/// Everything in the design that can cast a shadow, shaped as in 3D.
pub fn casters(doc: &Document) -> Vec<Caster> {
    let mut out: Vec<Caster> = loma_core::query::roofs(doc).iter().map(solid).collect();
    let walls = loma_core::query::house_outlines(doc);
    for o in &doc.objects {
        match &o.kind {
            ObjectKind::Structure {
                footprint, height, ..
            } => {
                let pts = footprint.flatten(10.0);
                if pts.len() >= 3 {
                    out.push(Caster::Prism {
                        footprint: pts,
                        bottom: 0.0,
                        height: height.max(1.0),
                    });
                }
            }
            // a room is covered, roof or not: a solid block at its height
            ObjectKind::Room { shape, height, .. } => {
                let pts = shape.flatten(10.0);
                if pts.len() >= 3 {
                    let (bottom, height) = doc.reach(o.storey, height.max(1.0));
                    out.push(Caster::Prism {
                        footprint: pts,
                        bottom,
                        height,
                    });
                }
            }
            ObjectKind::Wall { height, .. } => out.extend(
                walls
                    .get(&o.id)
                    .filter(|w| w.start.distance(w.end) > 1e-6)
                    .map(|w| {
                        let (bottom, height) = doc.reach(o.storey, height.max(1.0));
                        Caster::Prism {
                            footprint: w.polygon(),
                            bottom,
                            height,
                        }
                    }),
            ),
            ObjectKind::Linear {
                kind: LinearKind::Fence | LinearKind::Wall | LinearKind::Hedge,
                shape,
                thickness,
                height,
            } => {
                let pts = shape.flatten(10.0);
                for w in pts.windows(2) {
                    if let Some(footprint) = segment_box(w[0], w[1], *thickness) {
                        out.push(Caster::Prism {
                            footprint,
                            bottom: 0.0,
                            height: height.max(1.0),
                        });
                    }
                }
            }
            ObjectKind::Plant {
                position,
                spread,
                height,
                symbol,
                category,
                ..
            } => {
                let (r, h) = (spread.max(1.0) / 2.0, height.max(1.0));
                let crown = |bottom: f64, top: f64, cone: bool| Caster::Crown {
                    centre: *position,
                    radius: r,
                    bottom,
                    top,
                    cone,
                };
                out.push(match category {
                    PlantCategory::Tree | PlantCategory::FruitTree => {
                        if *symbol == PlantSymbol::Conifer {
                            crown(0.2 * h, h, true)
                        } else {
                            crown(0.3 * h, h, false)
                        }
                    }
                    PlantCategory::Grass => crown(0.0, h, true),
                    PlantCategory::Shrub | PlantCategory::Climber | PlantCategory::Other => {
                        crown(0.0, h, false)
                    }
                    // a mound: centre at 0.35 h, reaching 0.65 h above and below it
                    PlantCategory::Perennial
                    | PlantCategory::Annual
                    | PlantCategory::Herb
                    | PlantCategory::Vegetable => crown(-0.3 * h, h, false),
                });
            }
            _ => {}
        }
    }
    out
}

/// Whether `p` is inside the polygon, by the non-zero rule the plan fills
/// shapes with (so a crossed footprint is solid wherever it's drawn filled).
fn inside(poly: &[Point], p: Point) -> bool {
    let mut winding = 0i32;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        let side = (b - a).cross(p - a);
        if a.y <= p.y {
            if b.y > p.y && side > 0.0 {
                winding += 1;
            }
        } else if b.y <= p.y && side < 0.0 {
            winding -= 1;
        }
    }
    winding != 0
}

/// Whether segments ab and cd cross or touch.
fn segments_meet(a: Point, b: Point, c: Point, d: Point) -> bool {
    let cross = |o: Point, p: Point, q: Point| (p - o).cross(q - o);
    let (d1, d2) = (cross(c, d, a), cross(c, d, b));
    let (d3, d4) = (cross(a, b, c), cross(a, b, d));
    (d1 * d2 <= 0.0) && (d3 * d4 <= 0.0) && !(d1 == 0.0 && d2 == 0.0 && d3 == 0.0 && d4 == 0.0)
}

/// The smallest value of the quadratic a·t² + b·t + c over [t0, t1].
fn quadratic_min(a: f64, b: f64, c: f64, t0: f64, t1: f64) -> f64 {
    let f = |t: f64| (a * t + b) * t + c;
    let mut best = f(t0).min(f(t1));
    if a > 0.0 {
        let t = (-b / (2.0 * a)).clamp(t0, t1);
        best = best.min(f(t));
    }
    best
}

/// Whether the ground point `p` is in the shadow of `c` with the sun at `sun`.
pub fn in_shadow(c: &Caster, p: Point, sun: SunDir) -> bool {
    if sun.altitude <= 0.0 {
        return true; // no sun at all
    }
    let u = sun.toward();
    match c {
        Caster::Prism {
            footprint,
            bottom,
            height,
        } => {
            // the ray towards the sun is between bottom and top from here to there
            let start = p + u * sun.reach(*bottom);
            let end = p + u * sun.reach(*height);
            inside(footprint, start)
                || inside(footprint, end)
                || (0..footprint.len()).any(|i| {
                    let j = (i + 1) % footprint.len();
                    segments_meet(start, end, footprint[i], footprint[j])
                })
        }
        Caster::Crown {
            centre,
            radius,
            bottom,
            top,
            cone,
        } => {
            // the ray: horizontal q + t·w (from the crown's axis), height t·s
            let a = sun.altitude.to_radians();
            let (w, s) = (u * a.cos(), a.sin());
            let q = p - *centre;
            let (t0, t1) = (bottom.max(0.0) / s, top / s);
            if t1 < t0 {
                return false;
            }
            let (qq, qw, ww) = (q.dot(q), q.dot(w), w.dot(w));
            if *cone {
                // inside when |q + t·w| ≤ k·(top − t·s), k = radius per height
                let k = radius / (top - bottom).max(1.0);
                let k2 = k * k;
                let qa = ww - k2 * s * s;
                let qb = 2.0 * qw + 2.0 * k2 * top * s;
                let qc = qq - k2 * top * top;
                quadratic_min(qa, qb, qc, t0, t1) <= 0.0
            } else {
                // a spheroid between bottom and top: |q + t·w|²/r² + (t·s − m)²/b² ≤ 1
                let (m, b) = ((bottom + top) / 2.0, (top - bottom) / 2.0);
                let (r2, b2) = (radius * radius, (b * b).max(1.0));
                let qa = ww / r2 + s * s / b2;
                let qb = 2.0 * qw / r2 - 2.0 * s * m / b2;
                let qc = qq / r2 + m * m / b2 - 1.0;
                quadratic_min(qa, qb, qc, 0.0, t1) <= 0.0
            }
        }
        Caster::Solid { planes, top, .. } => {
            // the ray: p + along·u, up by along·rise; what is left of it
            // inside every plane so far
            let rise = sun.altitude.to_radians().tan();
            let (mut from, mut to) = (0.0f64, sun.reach(*top));
            for [a, b, c, d] in planes {
                let (here, per) = (d - a * p.x - b * p.y, a * u.x + b * u.y + c * rise);
                if per > 0.0 {
                    to = to.min(here / per);
                } else if per < 0.0 {
                    from = from.max(here / per);
                } else if here < 0.0 {
                    return false;
                }
                if from > to + 1e-6 {
                    return false;
                }
            }
            true
        }
    }
}

/// A box on the ground holding the whole shadow of `c`.
pub fn caster_shadow_bounds(c: &Caster, sun: SunDir) -> Rect {
    let away = -sun.toward();
    let (base, height) = match c {
        Caster::Prism {
            footprint, height, ..
        }
        | Caster::Solid {
            outline: footprint,
            top: height,
            ..
        } => {
            let mut r = Rect::from_points(footprint[0], footprint[0]);
            for p in footprint {
                r = r.union_pt(*p);
            }
            (r, *height)
        }
        Caster::Crown {
            centre,
            radius,
            top,
            ..
        } => (
            Rect::from_center_size(*centre, (2.0 * radius, 2.0 * radius)),
            *top,
        ),
    };
    let shifted = base + away * sun.reach(height);
    base.union(shifted)
}

// ---- hours of sun on a grid ----

/// Grid squares (mm), and how far past the garden the grid reaches.
const CELL: f64 = 250.0;
const MARGIN: f64 = 2000.0;
/// At most this many squares a side (bigger gardens get bigger squares).
const MAX_CELLS: usize = 400;
/// The sun is looked at every 15 minutes (in the middle of each quarter).
const STEP_HOURS: f32 = 0.25;
const STEPS_PER_DAY: u32 = 96;

/// Hours of sun per grid square.
#[derive(Clone, Debug, PartialEq)]
pub struct SunGrid {
    /// The top-left corner of the first square.
    pub origin: Point,
    /// Square size (mm).
    pub cell: f64,
    pub cols: usize,
    pub rows: usize,
    /// Row by row, from the top of the plan.
    pub hours: Vec<f32>,
}

impl SunGrid {
    /// The centre of square (col, row).
    pub fn centre(&self, col: usize, row: usize) -> Point {
        self.origin
            + Vec2::new(
                (col as f64 + 0.5) * self.cell,
                (row as f64 + 0.5) * self.cell,
            )
    }

    /// The whole grid on the plan.
    pub fn rect(&self) -> Rect {
        Rect::from_origin_size(
            self.origin,
            (self.cols as f64 * self.cell, self.rows as f64 * self.cell),
        )
    }

    /// Hours of sun at `p`, or `None` off the grid.
    pub fn hours_at(&self, p: Point) -> Option<f32> {
        let d = p - self.origin;
        if d.x < 0.0 || d.y < 0.0 {
            return None;
        }
        let (col, row) = ((d.x / self.cell) as usize, (d.y / self.cell) as usize);
        (col < self.cols && row < self.rows).then(|| self.hours[row * self.cols + col])
    }
}

fn plot_shape(doc: &Document) -> Option<&loma_core::geometry::Shape> {
    doc.objects.iter().find_map(|o| match &o.kind {
        ObjectKind::PlotBoundary { shape } if shape.is_finite() => Some(shape),
        _ => None,
    })
}

fn plot_bounds(doc: &Document) -> Option<Rect> {
    let pts = plot_shape(doc)?.flatten(10.0);
    let first = *pts.first()?;
    Some(
        pts.iter()
            .fold(Rect::from_points(first, first), |r, p| r.union_pt(*p)),
    )
}

/// The plot boundary as an SVG path (plan coordinates), to keep the map
/// inside the garden; `None` without one.
pub fn plot_outline(doc: &Document) -> Option<String> {
    Some(plot_shape(doc)?.to_bez_path().to_svg())
}

/// Whether `p` is in the garden: inside the plot boundary, or anywhere
/// when there isn't one.
pub fn in_garden(doc: &Document, p: Point) -> bool {
    plot_shape(doc).is_none_or(|shape| shape.contains(p))
}

/// An empty grid over the garden: the plot boundary if there is one, else
/// everything drawn, with room around. `None` for an empty design.
pub fn grid_for(doc: &Document) -> Option<SunGrid> {
    // the plot is the garden; without one, everything drawn and room around it
    let area = match plot_bounds(doc) {
        Some(plot) => plot,
        None => doc
            .objects
            .iter()
            .filter(|o| !matches!(o.kind, ObjectKind::Opening { .. }))
            .map(|o| crate::objects::object_bounds_in(doc, o))
            .reduce(|a, b| a.union(b))?
            .inflate(MARGIN, MARGIN),
    };
    let longest = area.width().max(area.height());
    let cell = CELL.max(longest / MAX_CELLS as f64);
    let cols = (area.width() / cell).ceil().max(1.0) as usize;
    let rows = (area.height() / cell).ceil().max(1.0) as usize;
    Some(SunGrid {
        origin: area.origin(),
        cell,
        cols,
        rows,
        hours: vec![0.0; cols * rows],
    })
}

/// How sunny a spot is, as plant labels put it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Band {
    /// 6 hours or more.
    Full,
    /// 3 to 6 hours.
    Part,
    /// Under 3 hours.
    Shade,
}

pub fn band(hours: f32) -> Band {
    if hours >= 6.0 {
        Band::Full
    } else if hours >= 3.0 {
        Band::Part
    } else {
        Band::Shade
    }
}

/// Which days the map is for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Span {
    /// The growing season of `year`, averaged.
    Season { year: i32 },
    /// One day.
    Day(Date),
}

/// The days to add up: one, or the 1st and 15th of each growing month
/// (April to September in the north, October to March in the south).
pub fn days(span: Span, lat: f64) -> Vec<Date> {
    match span {
        Span::Day(d) => vec![d],
        Span::Season { year } => {
            let months: &[u32] = if lat >= 0.0 {
                &[4, 5, 6, 7, 8, 9]
            } else {
                &[1, 2, 3, 10, 11, 12]
            };
            months
                .iter()
                .flat_map(|m| [1, 15].map(|d| Date::from_ymd(year, *m, d)))
                .flatten()
                .collect()
        }
    }
}

/// The first moment of `day` at `at`: local solar midnight, so the day
/// isn't split around noon.
fn day_start(at: GeoPoint, day: Date) -> f64 {
    let epoch = Date::from_ymd(1970, 1, 1).expect("a real date");
    day.days_since(epoch) as f64 * 86_400_000.0 - at.lon / 15.0 * 3_600_000.0
}

/// Add `weight` × a quarter hour of sun to every square that the sun
/// reaches in quarter `step` of `day`. `shade` is scratch space, one per square.
#[allow(clippy::too_many_arguments)]
fn quarter_hour(
    casters: &[Caster],
    at: GeoPoint,
    north: f64,
    day: Date,
    step: u32,
    grid: &mut SunGrid,
    weight: f32,
    shade: &mut [bool],
) {
    let t = day_start(at, day) + (step as f64 + 0.5) * (STEP_HOURS as f64) * 3_600_000.0;
    let sky = sun_position(at, t);
    if sky.altitude <= 0.0 {
        return;
    }
    let sun = SunDir {
        bearing: crate::compass::sun_bearing_on_plan(north, sky.azimuth),
        altitude: sky.altitude,
    };
    shade.fill(false);
    for c in casters {
        let b = caster_shadow_bounds(c, sun).intersect(grid.rect());
        if b.width() <= 0.0 || b.height() <= 0.0 {
            continue;
        }
        let col0 = ((b.x0 - grid.origin.x) / grid.cell).floor().max(0.0) as usize;
        let row0 = ((b.y0 - grid.origin.y) / grid.cell).floor().max(0.0) as usize;
        let col1 = (((b.x1 - grid.origin.x) / grid.cell).ceil() as usize).min(grid.cols);
        let row1 = (((b.y1 - grid.origin.y) / grid.cell).ceil() as usize).min(grid.rows);
        for row in row0..row1 {
            for col in col0..col1 {
                let i = row * grid.cols + col;
                if !shade[i] && in_shadow(c, grid.centre(col, row), sun) {
                    shade[i] = true;
                }
            }
        }
    }
    for (h, shaded) in grid.hours.iter_mut().zip(shade.iter()) {
        if !shaded {
            *h += STEP_HOURS * weight;
        }
    }
}

/// Add `weight` × the hours of direct sun on `day` to every square.
pub fn day_hours(
    casters: &[Caster],
    at: GeoPoint,
    north: f64,
    day: Date,
    grid: &mut SunGrid,
    weight: f32,
) {
    let mut shade = vec![false; grid.hours.len()];
    for step in 0..STEPS_PER_DAY {
        quarter_hour(casters, at, north, day, step, grid, weight, &mut shade);
    }
}

/// Everything a sun map depends on: when it changes, the map must be worked
/// out again; a new name, a price or a care note leave it alone.
#[derive(Clone, Debug, PartialEq)]
pub struct SunKey {
    id: uuid::Uuid,
    location: Option<GeoPoint>,
    north: f64,
    casters: Vec<Caster>,
    area: Option<(Point, f64, usize, usize)>,
    plot: Option<String>,
}

pub fn fingerprint(doc: &Document) -> SunKey {
    SunKey {
        id: doc.id,
        location: doc.location,
        north: doc.north,
        casters: casters(doc),
        area: grid_for(doc).map(|g| (g.origin, g.cell, g.cols, g.rows)),
        plot: plot_outline(doc),
    }
}

/// Working out a sun map a quarter hour at a time, so a page can do a few
/// steps between frames and stay responsive.
pub struct SunMapJob {
    casters: Vec<Caster>,
    at: GeoPoint,
    north: f64,
    days: Vec<Date>,
    /// Days finished, and quarter hours of the current day finished.
    done: usize,
    quarter: u32,
    shade: Vec<bool>,
    grid: SunGrid,
}

impl SunMapJob {
    /// `None` when the design has no location or nothing in it.
    pub fn new(doc: &Document, span: Span) -> Option<SunMapJob> {
        let at = doc.location?;
        let grid = grid_for(doc)?;
        Some(SunMapJob {
            casters: casters(doc),
            at,
            north: doc.north,
            days: days(span, at.lat),
            done: 0,
            quarter: 0,
            shade: vec![false; grid.hours.len()],
            grid,
        })
    }

    /// Work out one more quarter hour; true once every day is done.
    pub fn step(&mut self) -> bool {
        if let Some(day) = self.days.get(self.done).copied() {
            let weight = 1.0 / self.days.len() as f32;
            quarter_hour(
                &self.casters,
                self.at,
                self.north,
                day,
                self.quarter,
                &mut self.grid,
                weight,
                &mut self.shade,
            );
            self.quarter += 1;
            if self.quarter == STEPS_PER_DAY {
                self.quarter = 0;
                self.done += 1;
            }
        }
        self.done >= self.days.len()
    }

    /// Days done, and days in all.
    pub fn progress(&self) -> (usize, usize) {
        (self.done, self.days.len())
    }

    pub fn grid(&self) -> &SunGrid {
        &self.grid
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::doc_with;
    use loma_core::geometry::Shape;
    use loma_core::model::{AreaType, Covering, RoofStyle, StructureKind};

    fn wall() -> ObjectKind {
        ObjectKind::Linear {
            kind: LinearKind::Wall,
            shape: Shape::polyline(&[Point::new(0., 0.), Point::new(4000., 0.)], false),
            thickness: 200.,
            height: 2000.,
        }
    }

    fn shed() -> ObjectKind {
        ObjectKind::Structure {
            kind: StructureKind::Shed,
            footprint: Shape::rect(Point::new(9000., 9000.), 2000., 2000.),
            height: 2200.,
        }
    }

    fn sun(bearing: f64, altitude: f64) -> SunDir {
        SunDir { bearing, altitude }
    }

    fn shaded(kinds: Vec<ObjectKind>, p: (f64, f64), s: SunDir) -> bool {
        let doc = doc_with(kinds);
        casters(&doc)
            .iter()
            .any(|c| in_shadow(c, Point::new(p.0, p.1), s))
    }

    #[test]
    fn a_wall_shades_the_side_away_from_the_sun() {
        // sun towards plan-down: the shadow falls towards plan-up
        let s = sun(180.0, 45.0);
        assert!(shaded(vec![wall()], (2000., -1500.), s));
        assert!(!shaded(vec![wall()], (2000., -2500.), s));
        assert!(!shaded(vec![wall()], (2000., 1000.), s), "the sunny side");
    }

    #[test]
    fn a_low_sun_makes_a_long_shadow() {
        // cot 26.565° = 2: a 2 m wall shades 4 m (plus half its thickness)
        let s = sun(180.0, 26.565_051);
        assert!(shaded(vec![wall()], (2000., -3900.), s));
        assert!(!shaded(vec![wall()], (2000., -4200.), s));
    }

    #[test]
    fn inside_a_building_is_always_shaded() {
        let shed = ObjectKind::Structure {
            kind: StructureKind::Shed,
            footprint: Shape::rect(Point::new(0., 0.), 2000., 2000.),
            height: 3000.,
        };
        for alt in [5.0, 45.0, 89.0] {
            assert!(
                shaded(vec![shed.clone()], (1000., 1000.), sun(123.0, alt)),
                "{alt}"
            );
        }
    }

    #[test]
    fn a_shrub_shades_the_ground_beside_it() {
        let shrub = ObjectKind::Plant {
            position: Point::new(0., 0.),
            spread: 2000.,
            height: 2000.,
            symbol: PlantSymbol::Round,
            category: PlantCategory::Shrub,
            catalog_id: None,
        };
        // sun to plan-right, 45° up: the shadow falls to plan-left
        let s = sun(90.0, 45.0);
        assert!(shaded(vec![shrub.clone()], (-1000., 0.), s));
        assert!(!shaded(vec![shrub.clone()], (-3500., 0.), s));
        assert!(!shaded(vec![shrub], (1500., 0.), s));
    }

    #[test]
    fn a_conifer_casts_a_pointed_shadow() {
        let fir = ObjectKind::Plant {
            position: Point::new(0., 0.),
            spread: 2000.,
            height: 6000.,
            symbol: PlantSymbol::Conifer,
            category: PlantCategory::Tree,
            catalog_id: None,
        };
        // sun to plan-down, 45° up: shadow up the plan, as long as the tree is tall
        let s = sun(180.0, 45.0);
        assert!(
            shaded(vec![fir.clone()], (0., -3000.), s),
            "under the crown's shadow"
        );
        assert!(
            shaded(vec![fir.clone()], (0., -5800.), s),
            "near the tip's shadow"
        );
        assert!(!shaded(vec![fir.clone()], (0., -6300.), s), "past the tip");
        assert!(
            !shaded(vec![fir], (900., -5800.), s),
            "the tip's shadow is narrow"
        );
    }

    #[test]
    fn only_solid_things_cast_shadows() {
        let lawn = ObjectKind::Area {
            area_type: AreaType::Lawn,
            shape: Shape::rect(Point::new(0., 0.), 5000., 5000.),
        };
        let fence = ObjectKind::Linear {
            kind: LinearKind::Fence,
            shape: Shape::polyline(
                &[
                    Point::new(0., 0.),
                    Point::new(3000., 0.),
                    Point::new(3000., 3000.),
                ],
                false,
            ),
            thickness: 50.,
            height: 1800.,
        };
        let doc = doc_with(vec![lawn, fence]);
        let cs = casters(&doc);
        assert_eq!(
            cs.len(),
            2,
            "one prism per fence segment, none for the lawn"
        );
        assert!(cs.iter().all(|c| matches!(c, Caster::Prism { .. })));
    }

    #[test]
    fn shadow_bounds_cover_the_shadow() {
        let doc = doc_with(vec![wall()]);
        let c = &casters(&doc)[0];
        let b = caster_shadow_bounds(c, sun(180.0, 45.0));
        assert!(b.contains(Point::new(2000., -1500.)), "{b:?}");
        assert!(b.y0 <= -2000.0 && b.y1 >= 100.0, "{b:?}");
    }

    // ---- hours on a grid ----

    const GREENWICH: GeoPoint = GeoPoint {
        lat: 51.48,
        lon: 0.0,
    };
    const SVALBARD: GeoPoint = GeoPoint {
        lat: 78.22,
        lon: 15.65,
    };

    fn lawn() -> ObjectKind {
        ObjectKind::Area {
            area_type: AreaType::Lawn,
            shape: Shape::rect(Point::new(0., 0.), 4000., 3000.),
        }
    }

    fn date(y: i32, m: u32, d: u32) -> Date {
        Date::from_ymd(y, m, d).unwrap()
    }

    fn day_map(kinds: Vec<ObjectKind>, at: GeoPoint, north: f64, day: Date) -> SunGrid {
        let doc = doc_with(kinds);
        let mut grid = grid_for(&doc).unwrap();
        day_hours(&casters(&doc), at, north, day, &mut grid, 1.0);
        grid
    }

    #[test]
    fn open_ground_gets_the_whole_day() {
        let grid = day_map(vec![lawn()], GREENWICH, 0.0, date(2024, 6, 21));
        // Greenwich midsummer: about 16 h 38 min from sunrise to sunset
        for h in &grid.hours {
            assert!((h - 16.6).abs() < 0.35, "{h}");
        }
    }

    #[test]
    fn a_wall_leaves_its_north_side_in_shade_and_turns_with_north() {
        let at = |g: &SunGrid, y: f64| g.hours_at(Point::new(2000., y)).unwrap();
        let kinds = vec![lawn(), wall()];
        let winter = date(2024, 12, 21);
        // north up the plan: the sun is down the plan, so up the plan is shaded
        let g = day_map(kinds.clone(), GREENWICH, 0.0, winter);
        assert!(
            at(&g, 1000.) > at(&g, -1000.) + 3.0,
            "{} vs {}",
            at(&g, 1000.),
            at(&g, -1000.)
        );
        // north turned round: the other side is the sunny one
        let g = day_map(kinds, GREENWICH, 180.0, winter);
        assert!(
            at(&g, -1000.) > at(&g, 1000.) + 3.0,
            "{} vs {}",
            at(&g, -1000.),
            at(&g, 1000.)
        );
    }

    #[test]
    fn polar_night_and_day() {
        let night = day_map(vec![lawn()], SVALBARD, 0.0, date(2024, 12, 21));
        assert!(night.hours.iter().all(|h| *h == 0.0));
        let day = day_map(vec![lawn()], SVALBARD, 0.0, date(2024, 6, 21));
        assert!(
            day.hours.iter().all(|h| (*h - 24.0).abs() < 1e-3),
            "{:?}",
            &day.hours[..3]
        );
    }

    #[test]
    fn the_growing_season_depends_on_the_hemisphere() {
        let north = days(Span::Season { year: 2025 }, 51.5);
        assert_eq!(north.len(), 12);
        assert_eq!(north[0], date(2025, 4, 1));
        assert_eq!(north[11], date(2025, 9, 15));
        let south = days(Span::Season { year: 2025 }, -33.9);
        assert_eq!(south.len(), 12);
        assert!(south.contains(&date(2025, 1, 1)) && south.contains(&date(2025, 3, 15)));
        assert!(south.contains(&date(2025, 10, 1)) && south.contains(&date(2025, 12, 15)));
        assert!(!south.contains(&date(2025, 6, 1)));
        assert_eq!(
            days(Span::Day(date(2025, 6, 21)), 0.0),
            vec![date(2025, 6, 21)]
        );
    }

    #[test]
    fn bands_follow_plant_labels() {
        assert_eq!(band(6.0), Band::Full);
        assert_eq!(band(5.9), Band::Part);
        assert_eq!(band(3.0), Band::Part);
        assert_eq!(band(2.9), Band::Shade);
    }

    #[test]
    fn the_grid_covers_the_garden_with_room_around() {
        let doc = doc_with(vec![lawn()]);
        let g = grid_for(&doc).unwrap();
        assert_eq!(g.cell, 250.0);
        assert_eq!(g.origin, Point::new(-2000., -2000.));
        assert_eq!((g.cols, g.rows), (32, 28));
        assert_eq!(g.hours_at(Point::new(-5000., 0.)), None);
        assert!(grid_for(&doc_with(vec![])).is_none());
    }

    #[test]
    fn with_a_plot_boundary_the_grid_is_just_the_plot() {
        let plot = ObjectKind::PlotBoundary {
            shape: Shape::rect(Point::new(1000., 500.), 6000., 4000.),
        };
        let doc = doc_with(vec![plot, lawn()]);
        let g = grid_for(&doc).unwrap();
        assert_eq!(g.origin, Point::new(1000., 500.));
        assert_eq!((g.cols, g.rows), (24, 16));
        assert!(plot_outline(&doc).unwrap().starts_with('M'));
        assert_eq!(plot_outline(&doc_with(vec![lawn()])), None);
    }

    #[test]
    fn a_season_job_runs_one_day_per_step() {
        let mut doc = doc_with(vec![lawn(), wall()]);
        assert!(
            SunMapJob::new(&doc, Span::Season { year: 2025 }).is_none(),
            "no location"
        );
        doc.location = Some(GREENWICH);
        let mut job = SunMapJob::new(&doc, Span::Season { year: 2025 }).unwrap();
        let mut steps = 0;
        while !job.step() {
            steps += 1;
        }
        // one step per quarter hour of each of the twelve days
        assert_eq!(steps + 1, 12 * 96);
        assert_eq!(job.progress(), (12, 12));
        // the same as adding up the twelve days by hand
        let mut by_hand = grid_for(&doc).unwrap();
        for d in days(Span::Season { year: 2025 }, GREENWICH.lat) {
            day_hours(&casters(&doc), GREENWICH, 0.0, d, &mut by_hand, 1.0 / 12.0);
        }
        for (a, b) in job.grid().hours.iter().zip(&by_hand.hours) {
            assert!((a - b).abs() < 1e-4);
        }
    }

    #[test]
    fn a_notch_in_a_building_gets_sun_from_above() {
        // a U-shaped building, open at the top of the plan
        let u = ObjectKind::Structure {
            kind: StructureKind::Shed,
            footprint: Shape::polyline(
                &[
                    Point::new(0., 0.),
                    Point::new(1000., 0.),
                    Point::new(1000., 2000.),
                    Point::new(2000., 2000.),
                    Point::new(2000., 0.),
                    Point::new(3000., 0.),
                    Point::new(3000., 3000.),
                    Point::new(0., 3000.),
                ],
                true,
            ),
            height: 2500.,
        };
        // high sun from up the plan: the notch is open to it
        assert!(!shaded(vec![u.clone()], (1500., 1000.), sun(0.0, 80.0)));
        assert!(
            shaded(vec![u.clone()], (500., 1000.), sun(0.0, 80.0)),
            "inside an arm"
        );
        // low sun from the side: the arm shades the notch
        assert!(shaded(vec![u], (1500., 1000.), sun(270.0, 30.0)));
    }

    #[test]
    fn a_crossed_footprint_is_solid_where_it_is_drawn_filled() {
        // a pentagram's middle is filled when drawn (non-zero), so it's inside
        let star: Vec<Point> = (0..5)
            .map(|i| {
                let a = (i as f64 * 144.0 - 90.0).to_radians();
                Point::new(2000. * a.cos(), 2000. * a.sin())
            })
            .collect();
        let shed = ObjectKind::Structure {
            kind: StructureKind::Shed,
            footprint: Shape::polyline(&star, true),
            height: 2000.,
        };
        assert!(shaded(vec![shed], (0., 0.), sun(10.0, 89.0)));
    }

    #[test]
    fn a_low_mound_shades_the_ground_it_covers() {
        let herb = ObjectKind::Plant {
            position: Point::new(0., 0.),
            spread: 600.,
            height: 400.,
            symbol: PlantSymbol::Leafy,
            category: PlantCategory::Herb,
            catalog_id: None,
        };
        assert!(shaded(vec![herb.clone()], (0., 0.), sun(180.0, 60.0)));
        assert!(!shaded(vec![herb], (0., 1000.), sun(180.0, 60.0)));
    }

    #[test]
    fn in_the_south_the_sunny_side_of_a_wall_faces_north() {
        const SYDNEY: GeoPoint = GeoPoint {
            lat: -33.87,
            lon: 151.21,
        };
        let at = |g: &SunGrid, y: f64| g.hours_at(Point::new(2000., y)).unwrap();
        let g = day_map(vec![lawn(), wall()], SYDNEY, 0.0, date(2024, 6, 21));
        // the sun is up the plan (north): plan-up of the wall is the sunny side
        assert!(
            at(&g, -1000.) > at(&g, 1000.) + 3.0,
            "{} vs {}",
            at(&g, -1000.),
            at(&g, 1000.)
        );
    }

    #[test]
    fn the_shadow_fingerprint_ignores_names_and_care() {
        let mut doc = doc_with(vec![lawn(), wall()]);
        let before = fingerprint(&doc);
        doc.name = "Renamed".into();
        assert_eq!(fingerprint(&doc), before);
        doc.north = 10.0;
        assert_ne!(fingerprint(&doc), before);
    }

    #[test]
    fn hover_hours_only_inside_the_plot() {
        let l = ObjectKind::PlotBoundary {
            shape: Shape::polyline(
                &[
                    Point::new(0., 0.),
                    Point::new(4000., 0.),
                    Point::new(4000., 2000.),
                    Point::new(2000., 2000.),
                    Point::new(2000., 4000.),
                    Point::new(0., 4000.),
                ],
                true,
            ),
        };
        let doc = doc_with(vec![l]);
        assert!(in_garden(&doc, Point::new(1000., 1000.)));
        assert!(
            !in_garden(&doc, Point::new(3000., 3000.)),
            "the L's missing corner"
        );
        assert!(
            in_garden(&doc_with(vec![lawn()]), Point::new(-500., -500.)),
            "no plot: anywhere"
        );
    }

    #[test]
    #[ignore]
    fn timing() {
        // a 20 × 15 m garden with 30 things casting shadows, for a season
        let mut kinds = vec![ObjectKind::Area {
            area_type: AreaType::Lawn,
            shape: Shape::rect(Point::new(0., 0.), 20_000., 15_000.),
        }];
        for i in 0..30 {
            let (x, y) = (
                (i % 6) as f64 * 3000. + 1000.,
                (i / 6) as f64 * 3000. + 1000.,
            );
            kinds.push(if i % 3 == 0 {
                ObjectKind::Linear {
                    kind: LinearKind::Hedge,
                    shape: Shape::polyline(&[Point::new(x, y), Point::new(x + 2000., y)], false),
                    thickness: 600.,
                    height: 1800.,
                }
            } else {
                ObjectKind::Plant {
                    position: Point::new(x, y),
                    spread: 2500.,
                    height: 4000.,
                    symbol: PlantSymbol::Round,
                    category: PlantCategory::Tree,
                    catalog_id: None,
                }
            });
        }
        let mut doc = doc_with(kinds);
        doc.location = Some(GREENWICH);
        let start = std::time::Instant::now();
        let mut job = SunMapJob::new(&doc, Span::Season { year: 2025 }).unwrap();
        while !job.step() {}
        println!(
            "season sun map: {:?} for {} cells",
            start.elapsed(),
            job.grid().hours.len()
        );
    }

    #[test]
    fn rooms_are_solid_blocks_and_house_walls_cast_with_their_joins() {
        let room = ObjectKind::Room {
            shape: Shape::rect(Point::ZERO, 4000., 3000.),
            holes: vec![],
            floor: loma_core::model::FloorFinish::Wood,
            height: 2700.,
            seed: None,
        };
        let wall = |a: (f64, f64), b: (f64, f64)| ObjectKind::Wall {
            start: Point::new(a.0, a.1),
            end: Point::new(b.0, b.1),
            thickness: 300.,
            height: 2500.,
        };
        let (w1, w2) = (
            wall((0., 0.), (4000., 0.)),
            wall((4000., 0.), (4000., 3000.)),
        );
        let sofa = crate::catalog::furniture_def("sofa-3")
            .unwrap()
            .kind_at(Point::new(9000., 0.));
        let c = casters(&doc_with(vec![room.clone(), w1, w2, sofa]));
        assert_eq!(c.len(), 3, "one room, two walls, no furniture");
        assert!(matches!(&c[0], Caster::Prism { height, .. } if *height == 2700.));
        // the corner is filled out to its point
        let Caster::Prism { footprint, .. } = &c[1] else {
            panic!()
        };
        assert!(
            footprint
                .iter()
                .any(|p| p.distance(Point::new(4150., -150.)) < 0.01),
            "{footprint:?}"
        );
        // a room's floor is in shade at any sun height
        for alt in [5., 45., 89.] {
            assert!(shaded(vec![room.clone()], (2000., 1500.), sun(180., alt)));
        }
        // and it shades the ground behind it like a wall
        assert!(shaded(vec![room.clone()], (2000., -1000.), sun(180., 45.)));
        assert!(!shaded(vec![room], (2000., 4500.), sun(180., 45.)));
    }

    #[test]
    fn raised_prisms() {
        // from 0 to 1000 up the plan, 3 to 4 m high; the sun up the plan at 45°
        let c = Caster::Prism {
            footprint: Shape::rect(Point::new(0., -1000.), 4000., 1000.).flatten(10.0),
            bottom: 3000.,
            height: 4000.,
        };
        let sun = SunDir {
            bearing: 0.,
            altitude: 45.,
        };
        let shaded = |y: f64| in_shadow(&c, Point::new(2000., y), sun);
        assert!(shaded(3500.));
        assert!(!shaded(1000.), "the sun shines under it");
        assert!(!shaded(4500.));
        let b = caster_shadow_bounds(&c, sun);
        assert!(b.y0 <= 2000. && b.y1 >= 4000.);
    }

    /// A 5 × 4 m room and wall on the ground, a room reaching 1 m past them
    /// up the plan on the first floor.
    fn overhanging() -> Document {
        let room = |y: f64| ObjectKind::Room {
            shape: Shape::rect(Point::new(0., y), 5000., 4000. - y),
            holes: vec![],
            floor: loma_core::model::FloorFinish::Wood,
            height: 2500.,
            seed: None,
        };
        let mut d = doc_with(vec![room(0.), room(-1000.)]);
        let id = loma_core::model::StoreyId::new();
        d.ground_ceiling = Some(2500.);
        d.storeys = vec![loma_core::model::Storey {
            id,
            name: String::new(),
            ceiling: 2500.,
        }];
        d.objects[1].storey = Some(id);
        d
    }

    #[test]
    fn an_overhang_shades_the_ground_under_it() {
        let cs = casters(&overhanging());
        let sun = SunDir {
            bearing: 0.,
            altitude: 75.,
        };
        let shaded = |y: f64| cs.iter().any(|c| in_shadow(c, Point::new(2500., y), sun));
        assert!(shaded(-100.));
        assert!(!shaded(-3000.));
        // low sun gets in under it
        let low = SunDir {
            bearing: 0.,
            altitude: 20.,
        };
        assert!(
            !cs.iter()
                .any(|c| in_shadow(c, Point::new(2500., -100.), low))
        );
    }

    #[test]
    fn raising_the_ground_floor_changes_the_sun_map() {
        let mut d = overhanging();
        let before = fingerprint(&d);
        d.ground_ceiling = Some(2800.);
        assert_ne!(fingerprint(&d), before);
    }

    /// A piece of roof on 2.5 m walls (none drawn), 8 × 6 m.
    fn roof(style: RoofStyle, rotation: f64) -> ObjectKind {
        ObjectKind::Roof {
            center: Point::new(1000., 500.),
            length: 8000.,
            width: 6000.,
            rotation,
            style,
            pitch: 35.,
            overhang: 300.,
            covering: Covering::Felt,
        }
    }

    const STYLES: [RoofStyle; 4] = [
        RoofStyle::Gable,
        RoofStyle::Hip,
        RoofStyle::Slope,
        RoofStyle::Flat,
    ];

    #[test]
    fn a_ridge_shades_further() {
        let d = doc_with(vec![roof(RoofStyle::Gable, 0.)]);
        let top = loma_core::query::roofs(&d)[0].top;
        assert!((top - 2500. - 3000. * 35f64.to_radians().tan()).abs() < 1.);
        let cs = casters(&d);
        // the sun up the plan, square to the ridge at y = 500
        let sun = sun(0., 30.);
        let end = 500. + top / 30f64.to_radians().tan();
        let shaded = |y: f64| cs.iter().any(|c| in_shadow(c, Point::new(1000., y), sun));
        assert!(shaded(end - 1.) && !shaded(end + 1.), "{end}");
        let b = caster_shadow_bounds(&cs[0], sun);
        assert!(b.y1 >= end && b.y0 <= 500. - 3300.);
    }

    #[test]
    fn shaded_as_the_3d_shape() {
        for style in STYLES {
            let d = doc_with(vec![roof(style, 20.)]);
            let plan = &loma_core::query::roofs(&d)[0];
            let eaves = plan.eaves.iter().filter_map(|p| plan.up_at(*p));
            let low = eaves.fold(f64::INFINITY, f64::min);
            let cs = casters(&d);
            let (mut in_shade, mut wrong) = (0, 0);
            for k in 0..1000 {
                let f = |n: f64| (k as f64 * n).fract();
                let p = Point::new(
                    f(0.6180339) * 30_000. - 14_000.,
                    f(0.7548777) * 30_000. - 14_500.,
                );
                let sun = sun(f(0.5698403) * 360., 8. + f(0.3819660) * 75.);
                let (u, t) = (sun.toward(), sun.altitude.to_radians().tan());
                // up the ray in steps of 5 mm of height
                let walked = (0..=((plan.top - low) / 5.) as usize + 1).any(|i| {
                    let up = (low + i as f64 * 5.).min(plan.top);
                    (plan.up_at(p + u * (up / t))).is_some_and(|roof| up <= roof + 1e-6)
                });
                in_shade += walked as usize;
                wrong += (walked != in_shadow(&cs[0], p, sun)) as usize;
            }
            // (a step can jump over a corner)
            assert!(
                in_shade >= 50 && wrong <= 3,
                "{style:?}: {in_shade}, {wrong} wrong"
            );
        }
    }

    #[test]
    fn a_flat_roof_shades_its_overhang() {
        let cs = casters(&doc_with(vec![roof(RoofStyle::Flat, 0.)]));
        // under the edge, 200 mm out from the wall at y = 3500
        let shaded = |at: SunDir| {
            cs.iter()
                .any(|c| in_shadow(c, Point::new(1000., 3700.), at))
        };
        assert!(shaded(sun(180., 89.)));
        assert!(!shaded(sun(180., 40.)), "low sun gets in under it");
    }

    #[test]
    fn hidden_roofs_shade_like_hidden_sheds() {
        let mut d = doc_with(vec![roof(RoofStyle::Hip, 0.), shed()]);
        let all = casters(&d);
        for l in &mut d.layers {
            l.visible = false;
        }
        assert_eq!(casters(&d), all);
        assert_eq!(all.len(), 2);
    }

    #[test]
    fn changing_the_pitch_redoes_the_map() {
        let mut d = doc_with(vec![roof(RoofStyle::Gable, 0.)]);
        let before = fingerprint(&d);
        d.objects[0].name = "Main roof".into();
        assert_eq!(fingerprint(&d), before);
        let ObjectKind::Roof { pitch, .. } = &mut d.objects[0].kind else {
            panic!()
        };
        *pitch = 40.;
        assert_ne!(fingerprint(&d), before);
    }
}
