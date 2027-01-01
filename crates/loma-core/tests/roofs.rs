//! Roofs: their slopes, how pieces meet, their file, and laying one on a house.

use std::time::Instant;

use kurbo::Vec2;
use loma_core::command::Command;
use loma_core::geometry::{Point, RoofLineKind, RoofPlan};
use loma_core::io::{from_json, to_json};
use loma_core::model::{
    Covering, Document, Object, ObjectId, ObjectKind, RoofStyle, Storey, StoreyId,
};
use loma_core::query::{
    LaidRoof, NoRoof, SnapKind, SnapSettings, hit_test, lay_roof, lay_roofs, roofs, snap,
};

const V6: &str = include_str!("fixtures/house_v6.loma.json");
const V7: &str = include_str!("fixtures/house_v7.loma.json");

fn roof(x: f64, y: f64, length: f64, width: f64) -> ObjectKind {
    ObjectKind::Roof {
        center: Point::new(x, y),
        length,
        width,
        rotation: 0.,
        style: RoofStyle::Gable,
        pitch: 35.,
        overhang: 300.,
        covering: Covering::Tiles,
    }
}

/// `kind` with its style, pitch, overhang and rotation.
fn with(mut kind: ObjectKind, s: RoofStyle, p: f64, over: f64, turn: f64) -> ObjectKind {
    if let ObjectKind::Roof {
        rotation,
        style,
        pitch,
        overhang,
        ..
    } = &mut kind
    {
        (*style, *pitch, *overhang, *rotation) = (s, p, over, turn);
    }
    kind
}

fn add(d: &mut Document, floor: Option<StoreyId>, kind: ObjectKind) -> ObjectId {
    let mut o = Object::new("", kind, d.layers[0].id);
    o.storey = floor;
    let id = o.id;
    let index = d.objects.len();
    d.apply(Command::Insert { object: o, index }, 0).unwrap();
    id
}

fn wall(a: (f64, f64), b: (f64, f64), height: f64) -> ObjectKind {
    ObjectKind::Wall {
        start: Point::new(a.0, a.1),
        end: Point::new(b.0, b.1),
        thickness: 300.,
        height,
    }
}

/// Four walls whose outer faces make this rectangle.
fn room(d: &mut Document, floor: Option<StoreyId>, x: f64, y: f64, w: f64, h: f64, high: f64) {
    let (l, t, r, b) = (x + 150., y + 150., x + w - 150., y + h - 150.);
    for (p, q) in [
        ((l, t), (r, t)),
        ((r, t), (r, b)),
        ((r, b), (l, b)),
        ((l, b), (l, t)),
    ] {
        add(d, floor, wall(p, q, high));
    }
}

fn doc(kinds: Vec<ObjectKind>) -> Document {
    let mut d = Document::new("g", 0);
    for k in kinds {
        add(&mut d, None, k);
    }
    d
}

fn one(kind: ObjectKind) -> RoofPlan {
    roofs(&doc(vec![kind])).remove(0)
}

fn m2(plans: &[RoofPlan]) -> f64 {
    plans
        .iter()
        .flat_map(|p| &p.faces)
        .map(|f| f.area)
        .sum::<f64>()
        / 1e6
}

fn ring_area(r: &[Point]) -> f64 {
    (1..r.len().saturating_sub(1))
        .map(|i| (r[i] - r[0]).cross(r[i + 1] - r[0]) / 2.)
        .sum::<f64>()
        .abs()
}

/// What is seen of them from above (m²).
fn from_above(plans: &[RoofPlan]) -> f64 {
    let seen = plans.iter().flat_map(|p| &p.faces).flat_map(|f| &f.seen);
    seen.map(|r| ring_area(r)).sum::<f64>() / 1e6
}

fn inside(r: &[Point], p: Point) -> bool {
    let sides: Vec<f64> = (0..r.len())
        .map(|i| (r[(i + 1) % r.len()] - r[i]).cross(p - r[i]))
        .collect();
    sides.iter().all(|s| *s > 0.) || sides.iter().all(|s| *s < 0.)
}

fn near(a: f64, b: f64, by: f64) -> bool {
    (a - b).abs() <= by
}

fn length(p: &RoofPlan, kind: RoofLineKind) -> f64 {
    let of = p.lines.iter().filter(|l| l.kind == kind);
    of.map(|l| l.a.at.distance(l.b.at)).sum()
}

#[test]
fn a_gable() {
    let p = one(roof(0., 0., 10_900., 7900.));
    assert!(
        near(p.base, 2500., 1e-9) && near(p.top, 5265.8, 0.1),
        "{p:?}"
    );
    assert_eq!((p.faces.len(), p.gables.len()), (2, 2));
    for g in &p.gables {
        let tip = g.iter().map(|h| h.up).fold(0., f64::max);
        assert!(near(tip, 5265.8, 0.1), "{tip}");
        assert!(g.iter().all(|h| near(h.at.x.abs(), 5450., 1e-6)));
    }
    assert!(near(m2(std::slice::from_ref(&p)), 119.33, 0.01));
    let low = p.faces.iter().flat_map(|f| &f.outline).map(|h| h.up);
    assert!(near(low.fold(f64::MAX, f64::min), 2289.9, 0.1));
    assert!(near(length(&p, RoofLineKind::Ridge), 11_500., 1e-6));
    assert!(near(
        length(&p, RoofLineKind::Eaves),
        2. * (11_500. + 8500.),
        1e-6
    ));
}

#[test]
fn a_hip() {
    let p = one(with(
        roof(0., 0., 10_900., 7900.),
        RoofStyle::Hip,
        35.,
        300.,
        20.,
    ));
    assert_eq!((p.faces.len(), p.gables.len()), (4, 0));
    assert!(near(length(&p, RoofLineKind::Ridge), 3000., 1e-3));
    assert!(near(
        length(&p, RoofLineKind::Hip),
        4. * 4250. * 2f64.sqrt(),
        1e-3
    ));
    assert!(near(m2(&[p]), 119.33, 0.01));
}

#[test]
fn a_square_hip_is_a_pyramid() {
    let hip = |l, w| one(with(roof(0., 0., l, w), RoofStyle::Hip, 35., 300., 0.));
    let p = hip(6000., 6000.);
    assert_eq!(
        p.faces.iter().map(|f| f.outline.len()).collect::<Vec<_>>(),
        [3; 4]
    );
    assert!(length(&p, RoofLineKind::Ridge) < 1e-3);
    let p = hip(6000., 8000.);
    let ridge = p
        .lines
        .iter()
        .find(|l| l.kind == RoofLineKind::Ridge)
        .unwrap();
    assert!(
        near(ridge.a.at.x, ridge.b.at.x, 1e-6)
            && near(length(&p, RoofLineKind::Ridge), 2000., 1e-3)
    );
}

#[test]
fn a_slope_and_a_flat() {
    let p = one(with(
        roof(0., 0., 8000., 3000.),
        RoofStyle::Slope,
        15.,
        0.,
        0.,
    ));
    assert!(near(p.top, 3303.8, 0.1), "{}", p.top);
    assert_eq!((p.faces.len(), p.gables.len()), (1, 3));
    // it falls towards larger y
    assert!(near(p.up_at(Point::new(0., 1500.)).unwrap(), 2500., 1e-6));
    assert!(near(p.up_at(Point::new(0., -1500.)).unwrap(), 3303.8, 0.1));
    assert_eq!(p.up_at(Point::new(0., 1600.)), None);
    let p = one(with(
        roof(0., 0., 8000., 3000.),
        RoofStyle::Flat,
        15.,
        200.,
        0.,
    ));
    assert_eq!((p.faces.len(), p.gables.len()), (1, 0));
    assert_eq!(p.top, p.base);
    assert!(near(m2(&[p]), 8.4 * 3.4, 1e-6));
}

#[test]
fn a_wing_runs_into_the_house() {
    use RoofStyle::{Gable, Hip};
    for (a, b) in [(Gable, Gable), (Hip, Hip), (Gable, Hip), (Hip, Gable)] {
        // in the middle of the long side, and at its end
        for x in [0., 3000.] {
            let d = doc(vec![
                with(roof(0., 0., 10_000., 6000.), a, 35., 0., 0.),
                with(roof(x, 4500., 3000., 4000.), b, 35., 0., 90.),
            ]);
            let p = roofs(&d);
            assert!(near(m2(&p), 87.90, 0.02), "{a:?} {b:?} {x}: {}", m2(&p));
            assert!(near(from_above(&p), 72., 0.01));
            // the ridge ends on the main slope
            let high = 2500. + 2000. * 35f64.to_radians().tan();
            let ridge = p[1]
                .lines
                .iter()
                .find(|l| l.kind == RoofLineKind::Ridge)
                .unwrap();
            let end = if ridge.a.at.y < ridge.b.at.y {
                ridge.a
            } else {
                ridge.b
            };
            assert!(
                near(end.at.y, 1000., 1.) && near(end.up, high, 1.),
                "{end:?}"
            );
            let valleys: f64 = p.iter().map(|p| length(p, RoofLineKind::Valley)).sum();
            let want = if x == 0. { 2. } else { 1. } * 2000. * 2f64.sqrt();
            // (a gabled house's end wall beside the wing makes a second valley)
            assert!(valleys >= want - 2., "{valleys} {want}");
            for i in 0..1000 {
                let q = Point::new(-5000. + 10. * f64::from(i), -2999. + 7.49 * f64::from(i));
                let seen = p[1]
                    .faces
                    .iter()
                    .flat_map(|f| &f.seen)
                    .any(|s| inside(s, q));
                if let (true, Some(h), Some(w)) = (seen, p[0].up_at(q), p[1].up_at(q)) {
                    assert!(w >= h - 1e-2, "{q:?}");
                }
            }
        }
    }
}

#[test]
fn a_higher_wing_keeps_its_gable() {
    let mut d = Document::new("g", 0);
    room(&mut d, None, -5000., -3000., 10_000., 6000., 2500.);
    for (a, b) in [
        ((-1850., 3150.), (-1850., 5850.)),
        ((1850., 3150.), (1850., 5850.)),
    ] {
        add(&mut d, None, wall(a, b, 4000.));
    }
    add(&mut d, None, roof(0., 0., 10_000., 6000.));
    add(
        &mut d,
        None,
        with(
            roof(0., 4500., 3000., 4000.),
            RoofStyle::Gable,
            35.,
            300.,
            90.,
        ),
    );
    let p = roofs(&d);
    assert_eq!((p[0].base, p[1].base), (2500., 4000.));
    assert_eq!(p[1].gables.len(), 2);
    let top = p[1].eaves.iter().map(|q| q.y).fold(f64::MAX, f64::min);
    assert!(near(top, 3000., 1e-6), "{top}");
}

#[test]
fn eaves_high_above_hide_nothing() {
    // the wing's eaves float over the low roof beside it: both are there
    let mut d = Document::new("g", 0);
    room(&mut d, None, 0., 0., 4000., 4000., 2500.);
    room(&mut d, None, 4010., 0., 4000., 4000., 5000.);
    add(
        &mut d,
        None,
        with(
            roof(2000., 2000., 4000., 4000.),
            RoofStyle::Flat,
            35.,
            0.,
            0.,
        ),
    );
    add(
        &mut d,
        None,
        with(
            roof(6050., 2000., 4000., 4000.),
            RoofStyle::Flat,
            35.,
            300.,
            0.,
        ),
    );
    let p = roofs(&d);
    assert!(
        near(from_above(&p[..1]), 16., 1e-6),
        "{}",
        from_above(&p[..1])
    );
}

#[test]
fn twins_count_once() {
    let k = with(
        roof(700., 300., 9000., 5000.),
        RoofStyle::Hip,
        35.,
        300.,
        12.,
    );
    let alone = m2(&[one(k.clone())]);
    let p = roofs(&doc(vec![k.clone(), k]));
    assert!(near(m2(&p), alone, 1e-3));
    assert!(near(m2(&p[..1]), alone, 1e-3), "the earlier one is seen");
    assert!(!p[0].lines.is_empty() && p[1].lines.is_empty());
}

#[test]
fn three_at_a_corner() {
    let d = doc(vec![
        with(
            roof(5000., 3000., 10_000., 6000.),
            RoofStyle::Gable,
            35.,
            0.,
            0.,
        ),
        with(
            roof(2000., 7500., 7000., 4000.),
            RoofStyle::Hip,
            30.,
            0.,
            90.,
        ),
        with(
            roof(4000., 6500., 8000., 3000.),
            RoofStyle::Gable,
            50.,
            0.,
            0.,
        ),
    ]);
    let p = roofs(&d);
    // covered, counted on a fine grid
    let covered = (0..1100)
        .flat_map(|i| (0..1200).map(move |j| (i, j)))
        .filter(|(i, j)| {
            let q = Point::new(f64::from(*i) * 10. + 5., f64::from(*j) * 10. + 5.);
            p.iter().any(|p| p.up_at(q).is_some())
        })
        .count() as f64
        / 1e4;
    assert!(
        near(from_above(&p), covered, 0.05),
        "{} {covered}",
        from_above(&p)
    );
}

#[test]
fn it_stands_on_the_highest_wall() {
    let k = roof(0., 0., 6000., 4000.);
    let mut d = doc(vec![k.clone()]);
    room(&mut d, None, -3000., -2000., 6000., 4000., 2500.);
    assert_eq!(roofs(&d)[0].base, 2500.);
    add(&mut d, None, wall((0., -1900.), (0., 1900.), 2700.));
    assert_eq!(roofs(&d)[0].base, 2700.);
    // a wall that only ends here isn't under it
    add(&mut d, None, wall((2850., 0.), (9000., 0.), 4000.));
    assert_eq!(roofs(&d)[0].base, 2700.);

    let mut d = doc(vec![]);
    let top = StoreyId::new();
    d.ground_ceiling = Some(2600.);
    d.storeys = vec![Storey {
        id: top,
        name: String::new(),
        ceiling: 2400.,
    }];
    add(&mut d, Some(top), k);
    assert_eq!(roofs(&d)[0].base, 2900. + 2400.);
    add(&mut d, Some(top), wall((-2000., 0.), (2000., 0.), 2300.));
    assert_eq!(roofs(&d)[0].base, 2900. + 2300.);
}

#[test]
fn no_eaves_into_the_wall_above() {
    let mut d = Document::new("g", 0);
    let top = StoreyId::new();
    d.storeys = vec![Storey {
        id: top,
        name: String::new(),
        ceiling: 2500.,
    }];
    room(&mut d, Some(top), 0., 0., 10_000., 5000., 2500.);
    add(
        &mut d,
        None,
        with(
            roof(5000., 6500., 10_000., 3000.),
            RoofStyle::Slope,
            15.,
            300.,
            0.,
        ),
    );
    let p = &roofs(&d)[0];
    let ys = p.eaves.iter().map(|q| q.y);
    assert!(near(ys.clone().fold(f64::MAX, f64::min), 5000., 1e-6));
    assert!(near(ys.fold(f64::MIN, f64::max), 8300., 1e-6));
    assert_eq!(p.gables.len(), 2, "the wall above closes the high side");
}

#[test]
fn files() {
    let mut d = doc(vec![with(
        roof(1., 2., 9000., 6000.),
        RoofStyle::Hip,
        42.,
        250.,
        90.,
    )]);
    let text = to_json(&d).unwrap();
    assert!(text.contains("\"schema_version\": 7"));
    assert_eq!(from_json(&text).unwrap(), d);
    d.objects.clear();
    assert!(!to_json(&d).unwrap().contains("\"schema_version\": 7"));

    let old = to_json(&from_json(V6).unwrap()).unwrap();
    assert!(old.contains("\"schema_version\": 6") && !old.contains("roof"));
    let kept = from_json(V7).unwrap();
    let json = |s: &str| serde_json::from_str::<serde_json::Value>(s).unwrap();
    assert_eq!(json(&to_json(&kept).unwrap()), json(V7));
    assert!(
        kept.objects
            .iter()
            .any(|o| matches!(o.kind, ObjectKind::Roof { .. }))
    );
    let newer = V7.replacen("\"schema_version\": 7", "\"schema_version\": 8", 1);
    assert!(from_json(&newer).is_err());
}

#[test]
fn a_broken_file_is_repaired() {
    for (pitch, want) in [(-5., 5.), (90., 60.), (1e9, 60.)] {
        let mut k = with(roof(0., 0., 0., 1e9), RoofStyle::Gable, pitch, 1e7, 725.);
        let mut d = doc(vec![k.clone()]);
        assert!(d.repair());
        let ObjectKind::Roof {
            length,
            width,
            rotation,
            pitch,
            overhang,
            ..
        } = d.objects[0].kind
        else {
            panic!()
        };
        assert_eq!((length, width, rotation), (500., 50_000., 5.));
        assert_eq!((pitch, overhang), (want, 1000.));
        assert!(!d.repair());
        if let ObjectKind::Roof { center, .. } = &mut k {
            center.x = f64::NAN;
        }
        assert!(!k.is_finite());
    }
}

#[test]
fn picked_by_its_lines() {
    let d = doc(vec![roof(0., 0., 10_000., 6000.)]);
    let id = Some(d.objects[0].id);
    let hit = |x, y| hit_test(&d, Point::new(x, y), 50.);
    assert_eq!(hit(1000., 40.), id, "the ridge");
    assert_eq!(hit(1000., 3340.), id, "the eaves");
    assert_eq!(hit(1000., 500.), None);
    assert_eq!(hit(1000., 2800.), None);
    let s = SnapSettings {
        grid: None,
        objects: true,
        radius: 100.,
    };
    let r = snap(&d, Point::new(5040., 2950.), &s, &[]);
    assert_eq!(
        (r.kind, r.point),
        (SnapKind::Vertex, Point::new(5000., 3000.))
    );
}

/// Numbers that look random and are the same each time.
fn dice(seed: u64) -> impl FnMut(f64, f64) -> f64 {
    let mut s = seed;
    move |lo, hi| {
        s = s
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        lo + (hi - lo) * ((s >> 33) as f64 / (1u64 << 31) as f64)
    }
}

#[test]
fn two_thousand_pieces() {
    let many = |n: i32, spread: f64| {
        let mut r = dice(3);
        let mut d = Document::new("g", 0);
        let layer = d.layers[0].id;
        d.objects = (0..n)
            .map(|i| {
                let at = Vec2::new(f64::from(i % 50), f64::from(i / 50)) * spread;
                let k = with(
                    roof(at.x, at.y, r(500., 9000.), r(500., 9000.)),
                    [
                        RoofStyle::Gable,
                        RoofStyle::Hip,
                        RoofStyle::Slope,
                        RoofStyle::Flat,
                    ][i as usize % 4],
                    r(5., 60.),
                    300.,
                    r(0., 360.),
                );
                Object::new("", k, layer)
            })
            .collect();
        d
    };
    // (a heap in one place is slow to test without optimizing)
    let heap = if cfg!(debug_assertions) { 300 } else { 2000 };
    for (n, spread) in [(2000, 10_000.), (heap, 0.)] {
        let d = many(n, spread);
        let t = Instant::now();
        let p = roofs(&d);
        let took = t.elapsed();
        assert_eq!(p.len(), n as usize);
        assert!(m2(&p).is_finite());
        println!("{spread}: {took:?}");
        if !cfg!(debug_assertions) && spread > 0. {
            assert!(took.as_millis() < 200, "{took:?}");
        }
    }
}

// ---- laying a roof on a house

/// Outer walls round this outline (the outline is their outer faces), turned
/// by `deg` about the origin.
fn outline(d: &mut Document, floor: Option<StoreyId>, ring: &[(f64, f64)], deg: f64) {
    let (s, c) = deg.to_radians().sin_cos();
    let n = ring.len();
    let at = |i: usize| Vec2::new(ring[i % n].0, ring[i % n].1);
    // each corner moved in by half a wall; the ring goes clockwise on the plan
    let inner: Vec<Point> = (0..n)
        .map(|i| {
            let (a, p, b) = (at(i + n - 1), at(i), at(i + 1));
            let (v, w) = ((p - a) / (p - a).hypot(), (b - p) / (b - p).hypot());
            let q = p + Vec2::new(-v.y, v.x) * 150. + Vec2::new(-w.y, w.x) * 150.;
            Point::new(q.x * c - q.y * s, q.x * s + q.y * c)
        })
        .collect();
    for i in 0..n {
        let (a, b) = (inner[i], inner[(i + 1) % n]);
        add(d, floor, wall((a.x, a.y), (b.x, b.y), 2500.));
    }
}

fn turned(x: f64, y: f64, deg: f64) -> Point {
    let (s, c) = deg.to_radians().sin_cos();
    Point::new(x * c - y * s, x * s + y * c)
}

fn plan_m2(laid: &[LaidRoof]) -> f64 {
    laid.iter().map(|l| l.length * l.width).sum::<f64>() / 1e6
}

/// The design with what was laid on it, as gables at 35° without overhang.
fn built(d: &Document, laid: &[LaidRoof]) -> Vec<RoofPlan> {
    let mut d = d.clone();
    for l in laid {
        let k = ObjectKind::Roof {
            center: l.center,
            length: l.length,
            width: l.width,
            rotation: l.rotation,
            style: RoofStyle::Gable,
            pitch: 35.,
            overhang: 0.,
            covering: Covering::Tiles,
        };
        add(&mut d, None, k);
    }
    roofs(&d)
}

const PLAIN: [(f64, f64); 4] = [(0., 0.), (10_900., 0.), (10_900., 7900.), (0., 7900.)];
const L: [(f64, f64); 6] = [
    (0., 0.),
    (10_000., 0.),
    (10_000., 6000.),
    (4000., 6000.),
    (4000., 10_000.),
    (0., 10_000.),
];
const T: [(f64, f64); 8] = [
    (0., 0.),
    (12_000., 0.),
    (12_000., 6000.),
    (8000., 6000.),
    (8000., 9000.),
    (4000., 9000.),
    (4000., 6000.),
    (0., 6000.),
];
const U: [(f64, f64); 8] = [
    (0., 0.),
    (14_000., 0.),
    (14_000., 10_000.),
    (10_000., 10_000.),
    (10_000., 5000.),
    (4000., 5000.),
    (4000., 10_000.),
    (0., 10_000.),
];

#[test]
fn a_plain_house() {
    for deg in [0., 37., 90., -60.] {
        let mut d = doc(vec![]);
        outline(&mut d, None, &PLAIN, deg);
        let laid = lay_roof(&d, None, turned(3000., 3000., deg)).unwrap();
        let [l] = laid[..] else { panic!("{laid:?}") };
        assert!(
            near(l.length, 10_900., 1.) && near(l.width, 7900., 1.),
            "{l:?}"
        );
        assert!(l.center.distance(turned(5450., 3950., deg)) < 1.);
        let off = (l.rotation - deg).rem_euclid(180.);
        assert!(off < 0.01 || off > 179.99, "{l:?}");
        assert!(!l.lean_to);
    }
}

#[test]
fn houses_with_wings() {
    for (ring, pieces, m2_on_plan) in [(&L[..], 2, 76.), (&T[..], 2, 84.), (&U[..], 3, 110.)] {
        for deg in [0., 20.] {
            let mut d = doc(vec![]);
            outline(&mut d, None, ring, deg);
            let laid = lay_roof(&d, None, turned(2000., 2000., deg)).unwrap();
            assert_eq!(laid.len(), pieces, "{laid:?}");
            assert!(near(plan_m2(&laid), m2_on_plan, 0.05), "{laid:?}");
            // they run into each other, with one wall end fewer for each wing
            let p = built(&d, &laid);
            let want = m2_on_plan / 35f64.to_radians().cos();
            assert!(near(m2(&p), want, 0.1), "{} {want}", m2(&p));
            let gables: usize = p.iter().map(|p| p.gables.len()).sum();
            assert_eq!(gables, pieces + 1);
        }
    }
}

#[test]
fn inner_walls_and_loose_ends_change_nothing() {
    let mut d = doc(vec![]);
    outline(&mut d, None, &PLAIN, 0.);
    add(&mut d, None, wall((4000., 150.), (4000., 7750.), 2500.));
    add(&mut d, None, wall((4000., 3000.), (7000., 3000.), 2500.));
    add(
        &mut d,
        None,
        wall((10_750., 3000.), (15_000., 3000.), 2500.),
    );
    let laid = lay_roof(&d, None, Point::new(8000., 5000.)).unwrap();
    let [l] = laid[..] else { panic!("{laid:?}") };
    assert!(
        near(l.length, 10_900., 1.) && near(l.width, 7900., 1.),
        "{l:?}"
    );
}

#[test]
fn two_houses() {
    let mut d = doc(vec![]);
    outline(&mut d, None, &PLAIN, 0.);
    let far: Vec<_> = PLAIN.iter().map(|(x, y)| (x + 20_000., *y)).collect();
    outline(&mut d, None, &far, 0.);
    let laid = lay_roof(&d, None, Point::new(25_000., 3000.)).unwrap();
    assert_eq!(laid.len(), 1);
    assert!(laid[0].center.x > 20_000.);
}

#[test]
fn beside_a_taller_part() {
    let mut d = doc(vec![]);
    let top = StoreyId::new();
    d.storeys = vec![Storey {
        id: top,
        name: String::new(),
        ceiling: 2500.,
    }];
    outline(
        &mut d,
        None,
        &[(0., 0.), (10_000., 0.), (10_000., 8000.), (0., 8000.)],
        0.,
    );
    outline(
        &mut d,
        Some(top),
        &[(0., 0.), (10_000., 0.), (10_000., 5000.), (0., 5000.)],
        0.,
    );
    let p = Point::new(5000., 7000.);
    let laid = lay_roof(&d, None, p).unwrap();
    let [l] = laid[..] else { panic!("{laid:?}") };
    assert!(
        l.lean_to && near(l.length, 10_000., 1.) && near(l.width, 3000., 1.),
        "{l:?}"
    );
    assert!(l.center.distance(Point::new(5000., 6500.)) < 1.);
    assert!(
        near(l.rotation.rem_euclid(360.), 0., 1e-6),
        "falls away from the wall"
    );

    let above = lay_roof(&d, Some(top), Point::new(5000., 2000.)).unwrap();
    assert!(matches!(above[..], [l] if !l.lean_to && near(l.width, 5000., 1.)));
    // the whole house, whichever floor was clicked
    for (floor, at) in [
        (None, p),
        (None, Point::new(5000., 2000.)),
        (Some(top), Point::new(5000., 2000.)),
    ] {
        let all = lay_roofs(&d, floor, at).unwrap();
        let floors: Vec<_> = all.iter().map(|a| (a.0, a.1.lean_to)).collect();
        assert_eq!(floors, [(None, true), (Some(top), false)]);
    }
}

#[test]
fn only_what_is_not_covered() {
    let mut d = doc(vec![]);
    outline(&mut d, None, &L, 0.);
    let p = Point::new(2000., 2000.);
    add(&mut d, None, roof(5000., 3000., 10_000., 6000.));
    let laid = lay_roof(&d, None, p).unwrap();
    assert!(
        matches!(laid[..], [l] if near(l.length * l.width, 16e6, 1e4)),
        "{laid:?}"
    );
    // and it still runs into the one that was there
    assert!(near(laid[0].rotation.rem_euclid(180.), 90., 0.01));
    add(
        &mut d,
        None,
        with(
            roof(2000., 8000., 4000., 4000.),
            RoofStyle::Flat,
            35.,
            0.,
            0.,
        ),
    );
    assert_eq!(lay_roof(&d, None, p), Err(NoRoof::Covered));
    assert_eq!(lay_roofs(&d, None, p), Err(NoRoof::Covered));
}

#[test]
fn where_no_roof_can_be_laid() {
    let mut d = doc(vec![]);
    outline(&mut d, None, &PLAIN, 0.);
    assert_eq!(
        lay_roof(&d, None, Point::new(-500., 0.)),
        Err(NoRoof::Outside)
    );
    let slanted = [
        (20_000., 0.),
        (28_000., 2000.),
        (28_000., 8000.),
        (20_000., 8000.),
    ];
    outline(&mut d, None, &slanted, 0.);
    assert_eq!(
        lay_roof(&d, None, Point::new(24_000., 4000.)),
        Err(NoRoof::NotSquare)
    );
    // three walls are no house
    let mut d = doc(vec![]);
    for (a, b) in [
        ((0., 0.), (8000., 0.)),
        ((8000., 0.), (8000., 6000.)),
        ((8000., 6000.), (0., 6000.)),
    ] {
        add(&mut d, None, wall(a, b, 2500.));
    }
    for p in [Point::new(4000., 3000.), Point::new(4000., 0.)] {
        assert_eq!(lay_roof(&d, None, p), Err(NoRoof::Outside));
    }
    assert_eq!(
        lay_roof(&doc(vec![]), None, Point::ZERO),
        Err(NoRoof::Outside)
    );
}

#[test]
fn a_wall_under_a_roof_line_is_picked_first() {
    let mut d = doc(vec![wall((0., 0.), (8000., 0.), 2500.)]);
    let r = add(&mut d, None, roof(4000., 3000., 8300., 6300.));
    let w = d.objects[0].id;
    // the eaves are 450 from the middle of the wall
    assert_eq!(hit_test(&d, Point::new(4000., 0.), 500.), Some(w));
    assert_eq!(hit_test(&d, Point::new(4000., -450.), 500.), Some(r));
    assert_eq!(
        hit_test(&d, Point::new(4000., 3000.), 50.),
        Some(r),
        "its ridge"
    );
}

#[test]
fn hips_and_gables_cover_as_much() {
    let mut r = dice(11);
    for n in 0..400 {
        // an L of any size: all pieces at one pitch cover its plan / cos 35°
        let (w, h) = (r(5000., 14_000.).round(), r(5000., 14_000.).round());
        let (a, b) = (r(0.3, 0.7), r(0.3, 0.7));
        let ring = [
            (0., 0.),
            (w, 0.),
            (w, (h * b).round()),
            ((w * a).round(), (h * b).round()),
            ((w * a).round(), h),
            (0., h),
        ];
        let mut d = doc(vec![]);
        outline(&mut d, None, &ring, [0., 17.3, 90.][n % 3]);
        let laid = lay_roof(&d, None, turned(1000., 1000., [0., 17.3, 90.][n % 3])).unwrap();
        let covered = |style: RoofStyle| {
            let mut d = d.clone();
            for l in &laid {
                let k = with(
                    roof(l.center.x, l.center.y, l.length, l.width),
                    style,
                    35.,
                    300.,
                    l.rotation,
                );
                add(&mut d, None, k);
            }
            m2(&roofs(&d))
        };
        let (gable, hip) = (covered(RoofStyle::Gable), covered(RoofStyle::Hip));
        assert!(near(gable, hip, gable * 0.001), "{n}: {gable} {hip}");
    }
}

#[test]
fn a_tap_beside_a_wall_picks_the_wall() {
    // a phone: 40 mm to a pixel, 6 of them within reach
    let mut d = doc(vec![
        wall((0., 0.), (8000., 0.), 2500.),
        wall((0., 3100.), (8000., 3100.), 2500.),
    ]);
    let r = add(&mut d, None, roof(4000., 3000., 8300., 6300.));
    let (outer, inner) = (Some(d.objects[0].id), Some(d.objects[1].id));
    let hit = |y| hit_test(&d, Point::new(4000., y), 240.);
    // (its face is at -150, the eaves at -450, the ridge at 3000)
    for y in [-160., -230., -300.] {
        assert_eq!(hit(y), outer, "{y}");
    }
    for y in [-400., -450., -600.] {
        assert_eq!(hit(y), Some(r), "{y}");
    }
    for y in [2860., 2940., 3000.] {
        assert_eq!(hit(y), inner, "{y}");
    }
}
