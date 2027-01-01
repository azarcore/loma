//! Sheds, greenhouses, pergolas and raised beds.

use loma_core::geometry::{Point, Shape};
use loma_core::model::{Object, ObjectKind, StructureKind};

use crate::furniture::{PAINT, about, darker, grey};
use crate::parts::{Parts, Stuff};
use crate::{
    MeshBuilder, MeshData, Rgba, SurfaceKind, natural_color, rgba, surface_color, surfaces,
};
use Stuff::{Painted, Timber};

const ROOF: Rgba = grey(84, 82, 80);
/// A roof reaches out over the walls by no more than this (metres).
const OUT: f64 = 0.05;
/// How thick the boards of a raised bed are, and how far its soil is below
/// their top.
const EDGE: f64 = 0.04;
const SOIL_LOW: f64 = 0.03;

/// A rectangle on the plan: its middle, its turn, and half its longer and its
/// shorter side (metres).
struct Plot {
    at: [f64; 2],
    turn: f64,
    x: f64,
    z: f64,
}

/// The rectangle an outline is, if it is one.
fn rectangle(shape: &Shape) -> Option<Plot> {
    let all = surfaces::outline_m(shape);
    let n = all.len();
    // a point on a straight side is no corner
    let corner = |i: &usize| {
        let (p, q, r) = (all[(i + n - 1) % n], all[*i], all[(i + 1) % n]);
        let (v, w) = ([q[0] - p[0], q[1] - p[1]], [r[0] - q[0], r[1] - q[1]]);
        let size = v[0].hypot(v[1]) * w[0].hypot(w[1]);
        let ahead = v[0] * w[0] + v[1] * w[1] > 0.0;
        !(ahead && (v[0] * w[1] - v[1] * w[0]).abs() < 1e-3 * size)
    };
    let p: Vec<[f64; 2]> = (0..n).filter(corner).map(|i| all[i]).collect();
    let [a, b, c, d] = p[..] else {
        return None;
    };
    let side = |p: [f64; 2], q: [f64; 2]| [q[0] - p[0], q[1] - p[1]];
    let long = |v: [f64; 2]| v[0].hypot(v[1]);
    let sides = [side(a, b), side(b, c), side(c, d), side(d, a)];
    for i in 0..4 {
        let (v, w) = (sides[i], sides[(i + 1) % 4]);
        let lean = (v[0] * w[0] + v[1] * w[1]) / (long(v) * long(w));
        if lean.is_nan() || lean.abs() > 0.01 {
            return None;
        }
    }
    let at = [0, 1].map(|i| (a[i] + b[i] + c[i] + d[i]) / 4.0);
    let (v, w) = (sides[0], sides[1]);
    let (x, z) = if long(v) >= long(w) { (v, w) } else { (w, v) };
    Some(Plot {
        at,
        turn: x[1].atan2(x[0]),
        x: long(x) / 2.0,
        z: long(z) / 2.0,
    })
}

/// The heights of a pitched roof on a rectangle.
struct Roof {
    ridge: f64,
    /// How much it falls from the ridge to the wall.
    fall: f64,
    thick: f64,
}

impl Roof {
    fn new(r: &Plot, height: f64) -> Roof {
        let fall = (0.5 * r.z).min(0.35 * height);
        Roof {
            ridge: height,
            fall,
            thick: 0.06_f64.min(0.05 * height),
        }
    }

    /// The top of the roof, `z` from the middle.
    fn at(&self, r: &Plot, z: f64) -> f64 {
        self.ridge - self.fall * z.abs() / r.z
    }
}

fn shed(r: &Plot, height: f64, color: Rgba) -> Vec<MeshData> {
    let roof = Roof::new(r, height);
    let (sin, cos) = r.turn.sin_cos();
    let world = |x: f64, y: f64, z: f64| {
        let (px, pz) = (x * cos - z * sin, x * sin + z * cos);
        [r.at[0] + px, y, r.at[1] + pz]
    };
    let mut b = MeshBuilder::default();
    let wall = roof.at(r, r.z) - roof.thick;
    let corner = |x: f64, z: f64| {
        let p = world(x, 0.0, z);
        Point::new(p[0] * 1000.0, p[2] * 1000.0)
    };
    let (x, z) = (r.x, r.z);
    let outline = [corner(-x, -z), corner(x, -z), corner(x, z), corner(-x, z)];
    let _ = surfaces::add_prism(&mut b, &Shape::polyline(&outline, true), 0.0, wall);
    for s in [-1.0, 1.0] {
        let (p, q) = (world(s * x, wall, -z), world(s * x, wall, z));
        let tip = world(s * x, roof.ridge - roof.thick, 0.0);
        b.triangle(p, q, tip, [s * cos, 0.0, s * sin]);
    }
    let mut p = Parts::new([r.at[0], 0.0, r.at[1]], r.turn);
    let (ox, oz) = (x + OUT.min(0.2 * x), z + OUT.min(0.2 * z));
    for s in [-1.0, 1.0] {
        let low = roof.at(r, oz);
        let top = [
            [-ox, roof.ridge, 0.0],
            [ox, roof.ridge, 0.0],
            [ox, low, s * oz],
            [-ox, low, s * oz],
        ];
        p.panel(Painted, ROOF, top, roof.thick);
    }
    let mut made = p.finish();
    made.push(b.finish(SurfaceKind::Structure, color));
    made
}

/// A shed of any other outline: walls under a flat roof.
fn flat_shed(footprint: &Shape, height: f64, color: Rgba) -> Option<Vec<MeshData>> {
    let thick = 0.06_f64.min(0.05 * height);
    let (mut walls, mut roof) = (MeshBuilder::default(), MeshBuilder::default());
    surfaces::add_prism(&mut walls, footprint, 0.0, height - thick)?;
    surfaces::add_prism(&mut roof, footprint, height - thick, height)?;
    Some(vec![
        walls.finish(SurfaceKind::Structure, color),
        roof.finish(SurfaceKind::Painted, ROOF),
    ])
}

fn greenhouse(r: &Plot, height: f64, color: Rgba) -> Vec<MeshData> {
    let roof = Roof::new(r, height);
    let bar = 0.04_f64.min(0.1 * r.z).min(0.05 * height);
    let mut p = Parts::new([r.at[0], 0.0, r.at[1]], r.turn);
    let (x, z) = (r.x, r.z);
    // the glass is in the middle of the bars
    let (gx, gz) = (x - bar / 2.0, z - bar / 2.0);
    let eave = roof.at(r, gz) - bar / 2.0;
    let ridge = roof.ridge - bar / 2.0;
    let wall = eave - bar / 2.0;
    for s in [-1.0, 1.0] {
        let along = [s * z, s * (z - bar)];
        for y in [[0.0, bar], [wall, eave]] {
            p.block(Painted, color, [-x, x], y, along, 0.0);
        }
        let end = [s * x, s * (x - bar)];
        for y in [[0.0, bar], [wall, eave]] {
            p.block(Painted, color, end, y, [-z, z], 0.0);
        }
        let n = about(2.0 * x, 0.6, 60);
        for i in 0..=n {
            let a = -x + (2.0 * x - bar) * i as f64 / n as f64;
            p.block(Painted, color, [a, a + bar], [0.0, eave], along, 0.0);
            let rafter = [
                [a, roof.ridge, 0.0],
                [a + bar, roof.ridge, 0.0],
                [a + bar, roof.at(r, z), s * z],
                [a, roof.at(r, z), s * z],
            ];
            p.panel(Painted, color, rafter, bar);
        }
        let n = about(2.0 * z, 0.6, 30);
        for i in 1..n {
            let a = -z + (2.0 * z - bar) * i as f64 / n as f64;
            let up = roof.at(r, (a + bar / 2.0).abs() + bar / 2.0) - bar / 2.0;
            p.block(Painted, color, end, [0.0, up], [a, a + bar], 0.0);
        }
        p.pane([-gx, gx], [bar / 2.0, eave], s * gz);
        let g = s * gx;
        p.glass([
            [g, bar / 2.0, -gz],
            [g, bar / 2.0, gz],
            [g, eave, gz],
            [g, eave, -gz],
        ]);
        p.glass([
            [-gx, ridge, 0.0],
            [gx, ridge, 0.0],
            [gx, eave, s * gz],
            [-gx, eave, s * gz],
        ]);
        p.gable([[g, eave, -gz], [g, eave, gz], [g, ridge, 0.0]]);
    }
    let beam = [-bar / 2.0, bar / 2.0];
    p.block(
        Painted,
        PAINT,
        [-x, x],
        [roof.ridge - bar, roof.ridge],
        beam,
        0.0,
    );
    p.finish()
}

fn pergola(r: &Plot, height: f64, color: Rgba) -> Vec<MeshData> {
    let mut p = Parts::new([r.at[0], 0.0, r.at[1]], r.turn);
    let (x, z) = (r.x, r.z);
    let post = 0.1_f64.min(0.3 * z);
    let (beam, rafter) = (0.14_f64.min(0.07 * height), 0.12_f64.min(0.06 * height));
    let under = height - rafter;
    // one about every 2.5 m, and at both ends
    let rows = |long: f64| {
        let n = ((2.0 * long - post) / 2.5).ceil().clamp(1.0, 40.0) as usize;
        (0..=n).map(move |i| post / 2.0 - long + (2.0 * long - post) * i as f64 / n as f64)
    };
    let around = |m: f64, wide: f64| [m - wide / 2.0, m + wide / 2.0];
    let mut stand = |a: f64, b: f64| {
        let (x, z) = (around(a, post), around(b, post));
        p.block(Timber, color, x, [0.0, under - beam], z, 0.008);
    };
    for s in [-1.0, 1.0] {
        rows(x).for_each(|a| stand(a, s * (z - post / 2.0)));
        for b in rows(z).filter(|b| b.abs() < z - post) {
            stand(s * (x - post / 2.0), b);
        }
    }
    for s in [-1.0, 1.0] {
        let side = around(s * (z - post / 2.0), 0.6 * post);
        p.block(Timber, color, [-x, x], [under - beam, under], side, 0.006);
    }
    let thin = 0.5 * post;
    let n = about(2.0 * x, 0.5, 100);
    for i in 0..=n {
        let a = thin / 2.0 - x + (2.0 * x - thin) * i as f64 / n as f64;
        let over = [under, height];
        p.block(Timber, darker(color), around(a, thin), over, [-z, z], 0.006);
    }
    p.finish()
}

/// An outline moved in by `EDGE`, or None if nothing is left inside.
fn inside(pts: &[[f64; 2]]) -> Option<Vec<[f64; 2]>> {
    let turn = surfaces::signed_area2(pts).signum();
    let n = pts.len();
    let way = |i: usize| {
        let (p, q) = (pts[i % n], pts[(i + 1) % n]);
        let (x, z) = (q[0] - p[0], q[1] - p[1]);
        let len = x.hypot(z);
        (len, [-z / len * turn, x / len * turn]) // pointing in
    };
    let moved: Vec<[f64; 2]> = (0..n)
        .map(|i| {
            let ((_, a), (_, b)) = (way(i + n - 1), way(i));
            // where the two edges, both moved in, meet again
            let k = EDGE / (1.0 + a[0] * b[0] + a[1] * b[1]).max(0.2);
            [0, 1].map(|j| pts[i][j] + (a[j] + b[j]) * k)
        })
        .collect();
    // every edge still runs the way it did, or the bed is too narrow
    let sound = (0..n).all(|i| {
        let (p, q, a, b) = (pts[i], pts[(i + 1) % n], moved[i], moved[(i + 1) % n]);
        let same = (q[0] - p[0]) * (b[0] - a[0]) + (q[1] - p[1]) * (b[1] - a[1]);
        same > 0.0
    });
    let left = surfaces::signed_area2(&moved) * turn;
    (sound && left > 0.3 * surfaces::signed_area2(pts).abs()).then_some(moved)
}

fn outline(pts: &[[f64; 2]]) -> Shape {
    let pts: Vec<Point> = (pts.iter())
        .map(|p| Point::new(p[0] * 1000.0, p[1] * 1000.0))
        .collect();
    Shape::polyline(&pts, true)
}

/// A raised bed's soil and how high it is (metres).
fn soil(o: &Object) -> Option<(Shape, f64)> {
    let ObjectKind::Structure {
        kind: StructureKind::RaisedBed,
        footprint,
        height,
    } = &o.kind
    else {
        return None;
    };
    let height = height.max(1.0) / 1000.0;
    let pts = surfaces::outline_m(footprint);
    let soil = outline(&inside(&pts)?);
    let top = height - SOIL_LOW.min(0.3 * height);
    // only what can be filled
    surfaces::flat_polygon(&soil, top)?;
    Some((soil, top))
}

/// Where plants stand in a raised bed, up to its very edge, and how high.
pub(crate) fn planting(o: &Object) -> Option<(Shape, f64)> {
    let ObjectKind::Structure { footprint, .. } = &o.kind else {
        return None;
    };
    soil(o).map(|(_, top)| (footprint.clone(), top))
}

fn raised_bed(o: &Object, footprint: &Shape, height: f64, color: Rgba) -> Option<Vec<MeshData>> {
    let (soil, top) = soil(o)?;
    let (outer, inner) = (surfaces::outline_m(footprint), surfaces::outline_m(&soil));
    let mut edge = MeshBuilder::default();
    let ring = outline(&outer);
    surfaces::add_top_with_holes(&mut edge, &ring, std::slice::from_ref(&soil), height)?;
    surfaces::add_sides(&mut edge, &outer, 0.0, height, true);
    surfaces::add_sides(&mut edge, &inner, top, height, false);
    let mut earth = MeshBuilder::default();
    // down to the ground, so that no grass grows inside
    surfaces::add_prism(&mut earth, &soil, 0.0, top)?;
    let brown = natural_color(SurfaceKind::Bed).unwrap_or(ROOF);
    Some(vec![
        edge.finish(SurfaceKind::Timber, color),
        earth.finish(SurfaceKind::Bed, brown),
    ])
}

/// What a structure looks like; None for other objects, for an outline that
/// can't be built on, and for what the plan doesn't say more about.
pub(crate) fn structure(o: &Object) -> Option<Vec<MeshData>> {
    let ObjectKind::Structure {
        kind,
        footprint,
        height,
    } = &o.kind
    else {
        return None;
    };
    if !footprint.closed || !footprint.is_finite() || !height.is_finite() {
        return None;
    }
    let height = height.max(1.0) / 1000.0;
    let color = surface_color(o, SurfaceKind::Structure);
    let plot = rectangle(footprint);
    match (kind, plot) {
        (StructureKind::Shed, Some(r)) => Some(shed(&r, height, color)),
        (StructureKind::Shed, None) => flat_shed(footprint, height, color),
        (StructureKind::Greenhouse, Some(r)) => {
            let frame = o.style.fill.map_or(PAINT, rgba);
            Some(greenhouse(&r, height, frame))
        }
        (StructureKind::Pergola, Some(r)) => Some(pergola(&r, height, color)),
        (StructureKind::RaisedBed, _) => raised_bed(o, footprint, height, color),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::{doc_with, lawn_rect, plant_at};
    use crate::{Scene, build};

    fn rect(w: f64, d: f64, turn: f64) -> Shape {
        let (s, c) = f64::to_radians(turn).sin_cos();
        let p = |x: f64, y: f64| Point::new(5000. + x * c - y * s, 5000. + x * s + y * c);
        let (w, d) = (w / 2., d / 2.);
        Shape::polyline(&[p(-w, -d), p(w, -d), p(w, d), p(-w, d)], true)
    }

    fn make(kind: StructureKind, footprint: Shape, height: f64) -> ObjectKind {
        ObjectKind::Structure {
            kind,
            footprint,
            height,
        }
    }

    fn parts(s: &Scene) -> impl Iterator<Item = &MeshData> {
        (s.meshes.iter()).filter(|m| !matches!(m.kind, SurfaceKind::Ground | SurfaceKind::Lawn))
    }

    /// Bounds in the structure's own measures, from (5 m, 5 m).
    fn bounds(s: &Scene, turn: f64) -> [(f64, f64); 3] {
        let (sin, cos) = turn.to_radians().sin_cos();
        let mut out = [(f64::MAX, f64::MIN); 3];
        for p in parts(s).flat_map(|m| &m.positions) {
            let [x, y, z] = p.map(f64::from);
            assert!(x.is_finite() && y.is_finite() && z.is_finite());
            let (x, z) = (x - 5., z - 5.);
            for (b, v) in out
                .iter_mut()
                .zip([x * cos + z * sin, y, z * cos - x * sin])
            {
                *b = (b.0.min(v), b.1.max(v));
            }
        }
        out
    }

    #[test]
    fn a_shed_has_a_roof_within_its_height() {
        for turn in [0., 30., 90.] {
            let s = build(&doc_with(vec![make(
                StructureKind::Shed,
                rect(3000., 2000., turn),
                2200.,
            )]));
            let b = bounds(&s, turn);
            assert!((b[1].1 - 2.2).abs() < 1e-3 && b[1].0.abs() < 1e-3, "{b:?}");
            for (got, half) in [(b[0], 1.5), (b[2], 1.0)] {
                for v in [-got.0, got.1] {
                    assert!(v > half - 1e-4 && v < half + 0.0501, "{turn} {b:?}");
                }
            }
            // it slopes: most of the roof is lower than the ridge
            let roof = parts(&s).find(|m| m.kind == SurfaceKind::Painted).unwrap();
            assert!(roof.normals.iter().any(|n| n[1] > 0.5 && n[1] < 0.99));
        }
        let p = |x, y| Point::new(x, y);
        let l = [
            p(0., 0.),
            p(3000., 0.),
            p(3000., 1000.),
            p(1000., 1000.),
            p(1000., 3000.),
            p(0., 3000.),
        ];
        let s = build(&doc_with(vec![make(
            StructureKind::Shed,
            Shape::polyline(&l, true),
            2200.,
        )]));
        let all: Vec<[f32; 3]> = parts(&s).flat_map(|m| m.positions.clone()).collect();
        let top = all.iter().map(|p| p[1]).fold(0., f32::max);
        assert!((top - 2.2).abs() < 1e-3);
        assert!(all.iter().all(|p| p[0] > -0.0501 && p[2] < 3.0501));
        assert!(parts(&s).any(|m| m.kind == SurfaceKind::Structure));
        assert!(parts(&s).any(|m| m.kind == SurfaceKind::Painted));
    }

    #[test]
    fn a_greenhouse_is_glass_in_a_frame() {
        let s = build(&doc_with(vec![make(
            StructureKind::Greenhouse,
            rect(3000., 2000., 30.),
            2400.,
        )]));
        let b = bounds(&s, 30.);
        for (got, want) in b.iter().zip([(-1.5, 1.5), (0., 2.4), (-1., 1.)]) {
            assert!(
                (got.0 - want.0).abs() < 1e-3 && (got.1 - want.1).abs() < 1e-3,
                "{b:?}"
            );
        }
        let glass = parts(&s).find(|m| m.kind == SurfaceKind::Glass).unwrap();
        // four walls, two gables, two halves of the roof
        assert_eq!(glass.indices.len() / 3, 4 * 2 + 2 + 2 * 2);
        assert!(parts(&s).all(|m| m.kind != SurfaceKind::Structure));
    }

    #[test]
    fn you_can_stand_under_a_pergola() {
        let s = build(&doc_with(vec![
            lawn_rect(),
            make(StructureKind::Pergola, rect(6000., 3000., 0.), 2400.),
        ]));
        let m = parts(&s).find(|m| m.kind == SurfaceKind::Timber).unwrap();
        let mut posts = std::collections::BTreeSet::new();
        for t in m.indices.chunks(3) {
            let c = [t[0], t[1], t[2]].map(|i| m.positions[i as usize].map(f64::from));
            let y = c.map(|p| p[1]);
            let low = y.into_iter().fold(f64::MAX, f64::min);
            let high = y.into_iter().fold(f64::MIN, f64::max);
            if low > 1.9 || high < 0.1 {
                continue;
            }
            // a post: by an edge of the footprint, and thin
            let [x, z] = [0, 2].map(|i| c[0][i] - 5.);
            assert!(x.abs() > 2.89 || z.abs() > 1.39, "{c:?}");
            for p in &c {
                assert!((p[0] - 5. - x).abs() < 0.101 && (p[2] - 5. - z).abs() < 0.101);
            }
            posts.insert(((x / 0.6).round() as i32, z > 0.));
        }
        // at the ends and in between, on both sides
        assert!(posts.len() >= 8, "{posts:?}");
        let b = bounds(&s, 0.);
        assert!((b[0].1 - 3.).abs() < 1e-4 && (b[2].1 - 1.5).abs() < 1e-4);
        assert!((b[1].1 - 2.4).abs() < 1e-4);
    }

    #[test]
    fn grass_grows_under_a_pergola() {
        let lawn = || ObjectKind::Area {
            area_type: loma_core::model::AreaType::Lawn,
            shape: Shape::rect(Point::new(2000., 2000.), 6000., 6000.),
        };
        let blades = |kind| {
            let s = build(&doc_with(vec![
                lawn(),
                make(kind, rect(3000., 3000., 0.), 2400.),
            ]));
            let under = |p: &&[f32; 3]| (p[0] - 5.).abs() < 1.2 && (p[2] - 5.).abs() < 1.2;
            let all = s.cover.iter().flat_map(|c| &c.shape.positions);
            all.filter(under).count()
        };
        assert!(blades(StructureKind::Pergola) > 500);
        assert!(blades(StructureKind::Greenhouse) > 500);
        assert_eq!(blades(StructureKind::Shed), 0);
        assert_eq!(blades(StructureKind::RaisedBed), 0);
    }

    #[test]
    fn plants_stand_in_a_raised_bed() {
        let s = build(&doc_with(vec![
            make(StructureKind::RaisedBed, rect(2000., 1000., 30.), 400.),
            plant_at(5000., 5000., 300.),
            plant_at(8000., 5000., 300.),
        ]));
        assert!((s.plants[0].position[1] - 0.37).abs() < 1e-5);
        assert_eq!(s.plants[1].position[1], 0.);
        let b = bounds(&s, 30.);
        assert!((b[1].1 - 0.4).abs() < 1e-5 && (b[0].1 - 1.).abs() < 1e-4);
        let earth = parts(&s).find(|m| m.kind == SurfaceKind::Bed).unwrap();
        let tops = earth.positions.iter().map(|p| p[1]);
        assert!((tops.fold(0., f32::max) - 0.37).abs() < 1e-5);
        // the soil is 40 mm in from the edge all round
        let area = crate::tests::tri_area(earth);
        assert!((area - 1.92 * 0.92).abs() < 1e-3, "{area}");
    }

    #[test]
    fn any_structure_can_be_built() {
        use StructureKind::*;
        for kind in [Shed, Greenhouse, Pergola, RaisedBed, Furniture, Other] {
            let sizes = [30., 300., 3000., 60_000.];
            for w in sizes {
                for d in sizes {
                    for h in [0., 50., 2400., 20_000.] {
                        let s = build(&doc_with(vec![make(kind, rect(w, d, 10.), h)]));
                        assert_eq!(s.skipped, 0, "{kind:?} {w} {d} {h}");
                        let b = bounds(&s, 10.);
                        let h = h.max(1.) / 1000.;
                        let ok = b[1].0 > -1e-3 && (b[1].1 - h).abs() < 0.031;
                        assert!(ok, "{kind:?} {w} {d} {h} {b:?}");
                        for (got, size) in [(b[0], w), (b[2], d)] {
                            let most = size / 2000. + 0.051;
                            assert!(got.0 > -most && got.1 < most, "{kind:?} {w} {d} {h} {b:?}");
                        }
                    }
                }
            }
            // a round one, and one too narrow for soil
            let round = Shape::polyline(
                &(0..40)
                    .map(|i| {
                        let (s, c) = (std::f64::consts::TAU * f64::from(i) / 40.).sin_cos();
                        Point::new(5000. + 1500. * c, 5000. + 1500. * s)
                    })
                    .collect::<Vec<_>>(),
                true,
            );
            let s = build(&doc_with(vec![make(kind, round, 2000.)]));
            assert!(s.skipped == 0 && parts(&s).count() > 0, "{kind:?}");
        }
    }

    #[test]
    fn nothing_flickers() {
        use StructureKind::*;
        for kind in [Shed, Greenhouse, Pergola, RaisedBed] {
            let s = build(&doc_with(vec![make(kind, rect(3000., 2000., 0.), 2200.)]));
            let made: Vec<MeshData> = parts(&s).cloned().collect();
            assert_eq!(crate::parts::flicker(&made), None, "{kind:?}");
        }
    }

    #[test]
    fn a_greenhouse_keeps_the_colour_the_person_chose() {
        let mut d = doc_with(vec![make(
            StructureKind::Greenhouse,
            rect(3000., 2000., 0.),
            2200.,
        )]);
        let frame = |d: &_| {
            let s = build(d);
            let m = parts(&s).find(|m| m.kind == SurfaceKind::Painted).unwrap();
            m.paint[0]
        };
        assert!(frame(&d)[1] > 0.5);
        d.objects[0].style.fill = Some(loma_core::model::Color(255, 0, 0, 255));
        assert_eq!(frame(&d), [1., 0., 0.]);
    }

    #[test]
    fn a_point_on_a_side_changes_nothing() {
        let p = |x, y| Point::new(x, y);
        let five = [
            p(0., 0.),
            p(1500., 0.),
            p(3000., 0.),
            p(3000., 2000.),
            p(0., 2000.),
        ];
        for kind in [
            StructureKind::Shed,
            StructureKind::Greenhouse,
            StructureKind::Pergola,
        ] {
            let made = |pts: &[Point]| {
                let s = build(&doc_with(vec![make(
                    kind,
                    Shape::polyline(pts, true),
                    2200.,
                )]));
                parts(&s).cloned().collect::<Vec<_>>()
            };
            let four = [five[0], five[2], five[3], five[4]];
            assert_eq!(made(&five), made(&four), "{kind:?}");
        }
    }

    #[test]
    fn plants_at_the_edge_of_a_raised_bed_stand_in_it() {
        let s = build(&doc_with(vec![
            make(StructureKind::RaisedBed, rect(2000., 1000., 0.), 400.),
            plant_at(4020., 5000., 300.),
            plant_at(3980., 5000., 300.),
        ]));
        assert!((s.plants[0].position[1] - 0.37).abs() < 1e-5);
        assert_eq!(s.plants[1].position[1], 0.);
    }
}
