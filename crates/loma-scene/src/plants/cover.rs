//! Leaves on hedges and blades of grass on lawns.

use std::collections::HashMap;
use std::f32::consts::TAU;

use super::leaves::{Chance, Growing, PlantShape, UP, V};
use crate::noise::smooth;
use crate::{MeshData, Rgba, SurfaceKind};

/// Leaves or blades in one colour, in metres, where they stand.
#[derive(Clone, Debug, PartialEq)]
pub struct Cover {
    pub shape: PlantShape,
    pub color: Rgba,
    pub shadows: bool,
}

/// The most of them in a whole design.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Growth {
    pub hedge_triangles: u32,
    pub blades: u32,
    /// With more than this, all furniture is plain blocks.
    pub furniture_triangles: u32,
}

impl Growth {
    pub const FULL: Growth = Growth {
        hedge_triangles: 200_000,
        blades: 60_000,
        furniture_triangles: 300_000,
    };
    /// For phones and tablets.
    pub const LIGHT: Growth = Growth {
        hedge_triangles: 40_000,
        blades: 0,
        furniture_triangles: 100_000,
    };
}

/// How light a hedge is painted behind its leaves.
pub(crate) const BEHIND: f32 = 0.6;
/// Leaves on a square metre of hedge, and how long they are (metres).
const HEDGE_LEAVES: f32 = 1_300.0;
const HEDGE_LEAF_M: f32 = 0.055;
const LONGEST_LEAF_M: f32 = 0.12;
/// Leaves stand out from a hedge by no more than this.
const OUT_M: f32 = 0.04;
/// Blades on a square metre of lawn: at most, and at least (or none).
const MOST_BLADES: f32 = 1_500.0;
const LEAST_BLADES: f32 = 200.0;
/// Blades keep this far from whatever lies on the lawn (metres).
const CLEAR_M: f32 = 0.03;
/// What starts higher than this above a lawn leaves room for grass.
const HEADROOM_M: f32 = 0.5;

/// A triangle of a surface, its facing and its area.
struct Piece {
    corners: [V; 3],
    facing: V,
    area: f32,
}

fn v(p: [f32; 3]) -> V {
    V(p[0], p[1], p[2])
}

fn pieces(m: &MeshData) -> impl Iterator<Item = Piece> {
    m.indices.chunks(3).map(|t| {
        let corners = [0, 1, 2].map(|k| v(m.positions[t[k] as usize]));
        let [a, b, c] = corners;
        Piece {
            corners,
            facing: v(m.normals[t[0] as usize]),
            area: (b - a).cross(c - a).length() / 2.0,
        }
    })
}

impl Piece {
    fn anywhere(&self, r: &mut Chance) -> V {
        let (mut s, mut t) = (r.part(), r.part());
        if s + t > 1.0 {
            (s, t) = (1.0 - s, 1.0 - t);
        }
        let [a, b, c] = self.corners;
        a + (b - a) * s + (c - a) * t
    }

    /// Seen from above: whether `p` lies on it, or within `CLEAR_M` of it.
    fn covers(&self, p: V) -> bool {
        let q = |k: usize| (self.corners[k].0 - p.0, self.corners[k].2 - p.2);
        let (mut left, mut right, mut near) = (false, false, false);
        for k in 0..3 {
            let (a, b) = (q(k), q((k + 1) % 3));
            let side = a.0 * b.1 - a.1 * b.0;
            left |= side > 0.0;
            right |= side < 0.0;
            // from `p`, which is at 0, to this edge
            let (x, y) = (b.0 - a.0, b.1 - a.1);
            let along = -(a.0 * x + a.1 * y) / (x * x + y * y).max(1e-12);
            let t = along.clamp(0.0, 1.0);
            near |= (a.0 + x * t).hypot(a.1 + y * t) <= CLEAR_M;
        }
        near || !(left && right)
    }
}

/// Leaves for every hedge, and blades for every lawn, among all surfaces of
/// a design in the order they were drawn.
pub(crate) fn cover(meshes: &[MeshData], growth: Growth) -> Vec<Cover> {
    let of = |kind| (meshes.iter().enumerate()).filter(move |(_, m)| m.kind == kind);
    let grows = |p: &Piece| p.facing.1 > -0.5 && p.area.is_finite();
    let area = |kind| -> f32 {
        let all = of(kind).flat_map(|(_, m)| pieces(m));
        all.filter(grows).map(|p| p.area).sum()
    };
    let mut covers = vec![];
    let mut add = |g: Growing, color: Rgba, shadows| {
        let [r, green, b, _] = color;
        if !g.shape.indices.is_empty() {
            covers.push(Cover {
                shape: g.shape,
                color: [r, green, b, 1.0],
                shadows,
            });
        }
    };

    let budget = growth.hedge_triangles as f32 / 2.0;
    let per = (budget * 0.999 / area(SurfaceKind::Hedge).max(1e-3)).min(HEDGE_LEAVES);
    let long = (HEDGE_LEAF_M * (HEDGE_LEAVES / per).sqrt()).min(LONGEST_LEAF_M);
    let mut owed = 0.0;
    for (i, m) in of(SurfaceKind::Hedge) {
        let (mut g, mut r) = (Growing::default(), Chance::new(i as u32 + 7));
        for piece in pieces(m).filter(grows) {
            owed += piece.area * per;
            while owed >= 1.0 {
                owed -= 1.0;
                hedge_leaf(&mut g, &mut r, &piece, long);
            }
        }
        add(g, m.color, true);
    }

    let per = (growth.blades as f32 * 0.999 / area(SurfaceKind::Lawn).max(1e-3)).min(MOST_BLADES);
    if per < LEAST_BLADES {
        return covers;
    }
    let mut owed = 0.0;
    for (i, m) in of(SurfaceKind::Lawn) {
        let (mut g, mut r) = (Growing::default(), Chance::new(i as u32 + 11));
        let above = Above::new(meshes, i);
        for piece in pieces(m).filter(grows) {
            owed += piece.area * per;
            while owed >= 1.0 {
                owed -= 1.0;
                let foot = piece.anywhere(&mut r);
                if !above.covers(foot) {
                    blade(&mut g, &mut r, foot);
                }
            }
        }
        add(g, m.color, false);
    }
    covers
}

fn hedge_leaf(g: &mut Growing, r: &mut Chance, on: &Piece, long: f32) {
    let n = on.facing;
    let (a, turn) = (n.aside(), r.between(0.0, TAU));
    let along = (a * turn.cos() + n.cross(a) * turn.sin() + n * r.between(-0.2, 0.7)).unit();
    let along = along * (long * r.between(0.75, 1.0));
    let face = n + r.direction() * 0.7;
    // its middle over the hedge's side, its highest corner not too far out
    let half = 0.26 * along.length();
    let highest = (along.dot(n).max(0.0)).max(along.dot(n) * 0.45 + half);
    let out = r.between(-0.02, 0.02).min(OUT_M - highest);
    let foot = on.anywhere(r) - along * 0.5 + n * (0.5 * along.dot(n) + out);
    // lighter and darker clumps, a hand or two across
    let at = |v: f32| f64::from(v) / 0.22;
    let clump = smooth(at(foot.0 + 0.7 * foot.1), at(foot.2 + 0.7 * foot.1), 95);
    let c = r.between(0.66, 1.1) * (0.48 + 0.92 * clump);
    let paint = V(c * r.between(0.85, 1.1), c, c * 0.85);
    g.leaf(
        foot,
        along,
        face,
        0.52,
        n + UP * 0.2 + r.direction() * 0.3,
        paint,
    );
}

fn blade(g: &mut Growing, r: &mut Chance, foot: V) {
    let d = V::around(r.between(0.0, TAU));
    let side = d.cross(UP) * 0.004;
    let lit = UP + d * 0.3;
    let c = r.between(0.75, 1.1);
    let tip = foot + UP * r.between(0.03, 0.055) + d * r.between(0.0, 0.025);
    let low = V(0.62, 0.62, 0.62) * c;
    let a = g.corner(foot - side, lit, low);
    let b = g.corner(foot + side, lit, low);
    let c = g.corner(tip, lit, V(1.08, 1.08, 0.95) * c);
    g.shape.indices.extend([a, b, c]);
}

/// What lies or stands on one lawn, found by where it is.
struct Above {
    from: (f32, f32),
    cell: f32,
    pieces: Vec<Piece>,
    at: HashMap<(i32, i32), Vec<usize>>,
}

impl Above {
    fn new(meshes: &[MeshData], lawn: usize) -> Above {
        let range = |points: &[V], f: fn(&V) -> f32| {
            let all = points.iter().map(f);
            (
                all.clone().fold(f32::MAX, f32::min),
                all.fold(f32::MIN, f32::max),
            )
        };
        let ground: Vec<V> = meshes[lawn].positions.iter().map(|p| v(*p)).collect();
        let (x, z) = (range(&ground, |p| p.0), range(&ground, |p| p.2));
        let y = range(&ground, |p| p.1).1;
        let cell = ((x.1 - x.0).max(z.1 - z.0) / 60.0).max(0.4);
        let mut above = Above {
            from: (x.0, z.0),
            cell,
            pieces: vec![],
            at: HashMap::new(),
        };
        for (i, m) in meshes.iter().enumerate().filter(|(i, _)| *i != lawn) {
            // what is drawn later lies on top even at the same height
            let over = if i > lawn { y - 1e-5 } else { y + 1e-5 };
            let lowest = m.positions.iter().map(|p| p[1]).fold(f32::MAX, f32::min);
            if lowest > y + HEADROOM_M {
                continue;
            }
            // parts of many things share a mesh: there each counts by itself
            let parts = !m.lay.is_empty();
            for p in pieces(m) {
                let of = |f: fn(&V) -> f32| range(&p.corners, f);
                let ((x0, x1), (z0, z1)) = (of(|p| p.0), of(|p| p.2));
                let (low, high) = of(|p| p.1);
                let flat = p.facing.1 > 0.9 || (parts && p.facing.1 < -0.9);
                let seen = flat && high >= over && !(parts && low > y + HEADROOM_M);
                let away = x1 < x.0 - CLEAR_M
                    || x0 > x.1 + CLEAR_M
                    || z1 < z.0 - CLEAR_M
                    || z0 > z.1 + CLEAR_M;
                if !seen || away {
                    continue;
                }
                let (from, to) = (
                    above.cell_of(x0.max(x.0) - CLEAR_M, z0.max(z.0) - CLEAR_M),
                    above.cell_of(x1.min(x.1) + CLEAR_M, z1.min(z.1) + CLEAR_M),
                );
                let k = above.pieces.len();
                for i in from.0..=to.0 {
                    for j in from.1..=to.1 {
                        above.at.entry((i, j)).or_default().push(k);
                    }
                }
                above.pieces.push(p);
            }
        }
        above
    }

    fn cell_of(&self, x: f32, z: f32) -> (i32, i32) {
        let at = |v: f32| (v / self.cell).floor() as i32;
        (at(x - self.from.0), at(z - self.from.1))
    }

    fn covers(&self, p: V) -> bool {
        let here = self.at.get(&self.cell_of(p.0, p.2));
        here.is_some_and(|all| all.iter().any(|k| self.pieces[*k].covers(p)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::{doc_with, lawn_rect, plant_at};
    use crate::{Scene, build, build_with, rgba};
    use loma_core::geometry::{Point, Shape};
    use loma_core::model::*;

    fn line(points: &[(f64, f64)]) -> Shape {
        let points: Vec<Point> = points.iter().map(|p| Point::from(*p)).collect();
        Shape::polyline(&points, false)
    }

    fn hedge(points: &[(f64, f64)]) -> ObjectKind {
        ObjectKind::Linear {
            kind: LinearKind::Hedge,
            shape: line(points),
            thickness: 600.0,
            height: 1500.0,
        }
    }

    fn lawn(w: f64, h: f64) -> ObjectKind {
        area(AreaType::Lawn, Shape::rect(Point::ZERO, w, h))
    }

    fn area(area_type: AreaType, shape: Shape) -> ObjectKind {
        ObjectKind::Area { area_type, shape }
    }

    /// Where blades stand (metres).
    fn feet(s: &Scene) -> Vec<(f64, f64)> {
        let blades = s.cover.iter().filter(|c| !c.shadows);
        blades
            .flat_map(|c| c.shape.positions.chunks(3))
            .map(|b| {
                let middle = |i: usize| f64::from(b[0][i] + b[1][i]) / 2.0;
                (middle(0), middle(2))
            })
            .collect()
    }

    fn leaves(s: &Scene) -> u32 {
        let hedges = s.cover.iter().filter(|c| c.shadows);
        hedges.map(|c| c.shape.triangles()).sum()
    }

    #[test]
    fn a_hedge_grows_leaves_in_its_own_colour() {
        let mut d = doc_with(vec![hedge(&[(0., 0.), (5000., 0.)])]);
        let own = Color(120, 30, 40, 255);
        d.objects[0].style.stroke = Some(own);
        let s = build(&d);
        assert_eq!(s.cover.len(), 1);
        assert_eq!(s.cover[0].color, rgba(own));
        assert!(leaves(&s) > 10_000);
        let shape = &s.cover[0].shape;
        assert_eq!(shape.positions.len(), shape.normals.len());
        assert_eq!(shape.positions.len(), shape.paint.len());
        for p in &shape.positions {
            let near = -0.041..=5.041;
            assert!(near.contains(&p[0]), "{p:?}");
            assert!(
                p[1] >= -1e-6 && p[1] <= 1.541 && p[2].abs() <= 0.341,
                "{p:?}"
            );
        }
        // it doesn't look like a box: some leaves stand out on every side
        let any = |f: &dyn Fn(&[f32; 3]) -> bool| shape.positions.iter().any(f);
        assert!(any(&|p| p[1] > 1.51) && any(&|p| p[2] > 0.31) && any(&|p| p[2] < -0.31));
        // what's behind the leaves is darker
        let behind = s.meshes.iter().find(|m| m.kind == SurfaceKind::Hedge);
        assert!(behind.unwrap().paint.iter().all(|t| t[0] < 0.8));
    }

    #[test]
    fn long_hedges_stay_within_budget() {
        let long = [
            (0., 0.),
            (100_000., 0.),
            (100_000., 200_000.),
            (0., 200_000.),
        ];
        let s = build(&doc_with(vec![hedge(&long)]));
        assert!(leaves(&s) <= 200_000 && leaves(&s) > 150_000);
        let at = |x: f32, z: f32| {
            let near = |p: &[f32; 3]| (p[0] - x).abs() < 0.5 && (p[2] - z).abs() < 0.5;
            s.cover[0].shape.positions.iter().any(near)
        };
        assert!((0..100).all(|m| at(m as f32 + 0.5, 0.0)));
        assert!((0..200).all(|m| at(100.0, m as f32 + 0.5)));
        // several hedges share it
        let two = (0..2).map(|i| hedge(&[(0., f64::from(i) * 9e3), (3e5, f64::from(i) * 9e3)]));
        let s = build(&doc_with(two.collect()));
        assert!(s.cover.len() == 2 && leaves(&s) <= 200_000);
    }

    #[test]
    fn blades_stay_on_the_lawn() {
        let round = Shape::ellipse(Point::new(3000., 3000.), 3000., 2000.);
        let s = build(&doc_with(vec![area(AreaType::Lawn, round)]));
        let feet = feet(&s);
        assert!(feet.len() > 10_000 && feet.len() <= 60_000);
        for (x, z) in feet {
            let (a, b) = ((x - 3.0) / 3.0, (z - 3.0) / 2.0);
            assert!(a * a + b * b <= 1.001, "{x} {z}");
        }
        // short, and on the ground
        for p in &s.cover[0].shape.positions {
            assert!(p[1] > 0.0 && p[1] < 0.07);
        }
        assert_eq!(
            Some(s.cover[0].color),
            crate::natural_color(SurfaceKind::Lawn)
        );
    }

    /// Things lying or standing on the middle of a 4 × 3 m lawn, all of them
    /// over (2, 1.5), and whether they stand.
    fn on_a_lawn() -> Vec<(&'static str, ObjectKind, bool)> {
        let middle = || Shape::rect(Point::new(1500., 1000.), 1000., 1000.);
        let across = line(&[(1500., 1500.), (2500., 1500.)]);
        let linear = |kind| ObjectKind::Linear {
            kind,
            shape: across.clone(),
            thickness: 200.,
            height: 1200.,
        };
        let path = ObjectKind::Path {
            shape: across.clone(),
            width: 800.,
        };
        let shed = ObjectKind::Structure {
            kind: StructureKind::Shed,
            footprint: middle(),
            height: 2200.,
        };
        let room = ObjectKind::Room {
            shape: middle(),
            holes: vec![],
            floor: FloorFinish::Wood,
            height: 2500.,
            seed: None,
        };
        let wall = ObjectKind::Wall {
            start: Point::new(1500., 1500.),
            end: Point::new(2500., 1500.),
            thickness: 200.,
            height: 2500.,
        };
        let table = ObjectKind::Furniture {
            catalog_id: "dining_table".into(),
            center: Point::new(2000., 1500.),
            width: 1000.,
            depth: 800.,
            height: 750.,
            rotation: 0.,
        };
        vec![
            ("path", path, false),
            ("paving", area(AreaType::Paving, middle()), false),
            ("gravel", area(AreaType::Gravel, middle()), false),
            ("water", area(AreaType::Water, middle()), false),
            ("bed", area(AreaType::Bed, middle()), true),
            ("shed", shed, true),
            ("room", room, true),
            ("house wall", wall, true),
            ("wall", linear(LinearKind::Wall), true),
            ("hedge", linear(LinearKind::Hedge), true),
            ("table", table, true),
        ]
    }

    /// Blades within 3 cm of the middle's core, which every one of
    /// `on_a_lawn` covers.
    fn in_the_middle(s: &Scene) -> usize {
        let near = |&(x, z): &(f64, f64)| (1.52..=2.48).contains(&x) && (1.41..=1.59).contains(&z);
        feet(s).into_iter().filter(near).count()
    }

    #[test]
    fn nothing_grows_through_what_lies_on_a_lawn() {
        assert!(in_the_middle(&build(&doc_with(vec![lawn_rect()]))) > 50);
        for (name, thing, stands) in on_a_lawn() {
            let s = build(&doc_with(vec![lawn_rect(), thing.clone()]));
            assert_eq!(in_the_middle(&s), 0, "over: {name}");
            assert!(feet(&s).len() > 5_000, "{name}");
            // no blade leans over its edge either
            let paved = name == "paving";
            let edge =
                |&(x, z): &(f64, f64)| (1.48..2.52).contains(&x) && (0.98..2.02).contains(&z);
            assert!(!paved || !feet(&s).iter().any(edge));
            let s = build(&doc_with(vec![thing, lawn_rect()]));
            assert_eq!(in_the_middle(&s) == 0, stands, "under: {name}");
        }
    }

    #[test]
    fn a_plant_or_an_upper_floor_doesnt_stop_the_grass() {
        let s = build(&doc_with(vec![lawn_rect(), plant_at(2000., 1500., 900.)]));
        assert!(in_the_middle(&s) > 50);
        // what hangs well above it
        let mut b = crate::MeshBuilder::default();
        let square = Shape::rect(Point::ZERO, 4000., 3000.);
        crate::surfaces::add_top(&mut b, &square, 2.6).unwrap();
        let mut meshes = s.meshes.clone();
        meshes.push(b.finish(SurfaceKind::Floor, [1.0; 4]));
        let cover = cover(&meshes, Growth::FULL);
        assert_eq!(cover[0].shape.triangles(), s.cover[0].shape.triangles());
    }

    #[test]
    fn hidden_layers_dont_stop_the_grass() {
        let paving = Shape::rect(Point::ZERO, 4000., 3000.);
        let mut d = doc_with(vec![lawn_rect(), area(AreaType::Paving, paving)]);
        assert!(feet(&build(&d)).is_empty());
        let mut hidden = d.layers[0].clone();
        hidden.id = LayerId::new();
        hidden.visible = false;
        d.objects[1].layer = hidden.id;
        d.layers.push(hidden);
        assert!(in_the_middle(&build(&d)) > 50);
    }

    #[test]
    fn big_lawns_and_phones_have_no_blades() {
        assert!(!feet(&build(&doc_with(vec![lawn(17_000., 17_000.)]))).is_empty());
        assert!(feet(&build(&doc_with(vec![lawn(20_000., 20_000.)]))).is_empty());
        let long = hedge(&[(0., 0.), (100_000., 0.)]);
        let s = build_with(&doc_with(vec![lawn(5000., 5000.), long]), Growth::LIGHT);
        assert!(feet(&s).is_empty());
        assert!(leaves(&s) > 30_000 && leaves(&s) <= 40_000);
    }
}
