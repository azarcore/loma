//! The spaces between walls. y points down; sizes in mm.

use loma_core::geometry::{Point, Space, WallLine, spaces, wall_outlines};
use loma_core::model::ObjectId;
use uuid::Uuid;

type W = ((f64, f64), (f64, f64), f64);

fn lines(walls: &[W]) -> Vec<WallLine> {
    walls
        .iter()
        .enumerate()
        .map(|(i, &(a, b, thickness))| WallLine {
            id: ObjectId(Uuid::from_u128(i as u128 + 1)),
            start: Point::new(a.0, a.1),
            end: Point::new(b.0, b.1),
            thickness,
        })
        .collect()
}

fn found(walls: &[W]) -> Vec<Space> {
    spaces(&wall_outlines(&lines(walls)))
}

/// Walls through `pts` and back to the first.
fn ring(pts: &[(f64, f64)], thickness: f64) -> Vec<W> {
    (0..pts.len())
        .map(|i| (pts[i], pts[(i + 1) % pts.len()], thickness))
        .collect()
}

fn house() -> Vec<W> {
    ring(&[(0., 0.), (5000., 0.), (5000., 4000.), (0., 4000.)], 300.)
}

fn with(mut walls: Vec<W>, more: &[W]) -> Vec<W> {
    walls.extend_from_slice(more);
    walls
}

fn triangle() -> Vec<W> {
    ring(&[(0., 0.), (6000., 0.), (0., 6000.)], 200.)
}

fn ell() -> Vec<W> {
    ring(
        &[
            (0., 0.),
            (6000., 0.),
            (6000., 3000.),
            (3000., 3000.),
            (3000., 6000.),
            (0., 6000.),
        ],
        200.,
    )
}

fn four_way() -> Vec<W> {
    with(
        house(),
        &[
            ((2500., 0.), (2500., 4000.), 100.),
            ((0., 2000.), (5000., 2000.), 100.),
        ],
    )
}

fn pod() -> Vec<W> {
    with(
        house(),
        &ring(
            &[
                (2000., 1500.),
                (3000., 1500.),
                (3000., 2500.),
                (2000., 2500.),
            ],
            100.,
        ),
    )
}

#[track_caller]
fn areas(s: &[Space], want: &[f64]) {
    let got: Vec<f64> = s.iter().map(Space::area).collect();
    assert_eq!(got.len(), want.len(), "{got:?}");
    for (g, w) in got.iter().zip(want) {
        assert!((g - w).abs() <= 100., "{got:?} vs {want:?}");
    }
}

fn space(pts: &[(f64, f64)], holes: &[&[(f64, f64)]]) -> Space {
    let v = |p: &[(f64, f64)]| p.iter().map(|q| Point::new(q.0, q.1)).collect();
    Space {
        outer: v(pts),
        holes: holes.iter().map(|h| v(h)).collect(),
    }
}

#[test]
fn one_room_is_its_inside_faces() {
    let s = found(&house());
    areas(&s, &[4700. * 3700.]);
    assert_eq!(s[0].outer.len(), 4, "{:?}", s[0].outer);
    assert!(s[0].holes.is_empty());
}

#[test]
fn rooms_sharing_a_wall_touch_only_its_faces() {
    let s = found(&with(house(), &[((2500., 0.), (2500., 4000.), 100.)]));
    areas(&s, &[2300. * 3700., 2300. * 3700.]);
    assert!(s[0].overlap(&s[1]) < 1.);
}

#[test]
fn an_l_shape_and_a_triangle_are_exact() {
    let s = found(&ell());
    areas(&s, &[5800. * 5800. - 3000. * 3000.]);
    assert_eq!(s[0].outer.len(), 6, "{:?}", s[0].outer);
    let s = found(&triangle());
    let leg = 5800. - 100. * std::f64::consts::SQRT_2;
    areas(&s, &[leg * leg / 2.]);
    assert_eq!(s[0].outer.len(), 3, "{:?}", s[0].outer);
}

#[test]
fn walls_of_different_thickness() {
    let mut w = house();
    w[1].2 = 100.;
    areas(&found(&w), &[4800. * 3700.]);
}

#[test]
fn a_free_standing_wall_is_a_hole() {
    let s = found(&with(house(), &[((2000., 2000.), (3000., 2000.), 200.)]));
    areas(&s, &[4700. * 3700. - 1000. * 200.]);
    assert_eq!(s[0].holes.len(), 1);
    assert!(!s[0].contains(Point::new(2500., 2000.)));
    assert!(s[0].contains(Point::new(2500., 1000.)));
    assert!(!s[0].contains(Point::new(-500., 1000.)));
}

#[test]
fn a_room_within_a_room() {
    let s = found(&pod());
    areas(&s, &[4700. * 3700. - 1100. * 1100., 900. * 900.]);
    assert_eq!((s[0].holes.len(), s[1].holes.len()), (1, 0));
    assert!(s[0].overlap(&s[1]) < 1.);
}

#[test]
fn a_wall_ending_inside_a_room_leaves_one_room() {
    let s = found(&with(house(), &[((2500., 0.), (2500., 2000.), 100.)]));
    areas(&s, &[4700. * 3700. - 100. * 1850.]);
    assert_eq!((s[0].outer.len(), s[0].holes.len()), (8, 0));
}

#[test]
fn walls_that_cross_split_the_house_in_four() {
    areas(&found(&four_way()), &[2300. * 1800.; 4]);
}

#[test]
fn the_same_wall_twice_changes_nothing() {
    for extra in [house()[0], ((1000., 0.), (3000., 0.), 300.)] {
        let s = found(&with(house(), &[extra]));
        areas(&s, &[4700. * 3700.]);
        assert_eq!(s[0].outer.len(), 4, "{:?}", s[0].outer);
    }
}

#[test]
fn open_walls_enclose_nothing() {
    assert!(found(&house()[..3]).is_empty());
    assert!(found(&[]).is_empty());
    assert!(found(&[((0., 0.), (0., 0.), 100.)]).is_empty());
}

#[test]
fn slivers_are_ignored() {
    let s = found(&with(house(), &[((301., 0.), (301., 4000.), 300.)]));
    areas(&s, &[4399. * 3700.]);
}

#[test]
fn a_gap_too_narrow_to_see_is_closed() {
    // two walls side by side, 0.8 mm apart, each reaching from one side
    let s = found(&with(
        house(),
        &[
            ((2500., 0.), (2500., 2200.), 100.),
            ((2600.8, 1800.), (2600.8, 4000.), 100.),
        ],
    ));
    assert_eq!(s.len(), 2, "{s:?}");
    // 5 mm is a gap
    let s = found(&with(
        house(),
        &[
            ((2500., 0.), (2500., 2200.), 100.),
            ((2605., 1800.), (2605., 4000.), 100.),
        ],
    ));
    assert_eq!(s.len(), 1, "{s:?}");
}

#[test]
fn the_order_and_direction_of_walls_dont_matter() {
    let walls = four_way();
    let mut l = lines(&walls);
    let want = spaces(&wall_outlines(&l));
    l.reverse();
    for w in &mut l {
        std::mem::swap(&mut w.start, &mut w.end);
    }
    let got = spaces(&wall_outlines(&l));
    assert_eq!(got.len(), want.len());
    for (g, w) in got.iter().zip(&want) {
        assert_eq!(g.outer.len(), w.outer.len());
        for (a, b) in g.outer.iter().zip(&w.outer) {
            assert!(a.distance(*b) < 0.01, "{g:?} {w:?}");
        }
    }
}

#[test]
fn overlap_is_the_shared_area() {
    let hole: &[(f64, f64)] = &[(700., 100.), (900., 100.), (900., 300.), (700., 300.)];
    let a = space(
        &[(0., 0.), (1000., 0.), (1000., 1000.), (0., 1000.)],
        &[hole],
    );
    let b = space(
        &[(600., 0.), (2000., 0.), (2000., 1000.), (600., 1000.)],
        &[],
    );
    for o in [a.overlap(&b), b.overlap(&a)] {
        assert!((o - 360_000.).abs() < 1., "{o}");
    }
    // slanted sides that cross
    let t = space(&[(0., 0.), (1000., 0.), (0., 1000.)], &[]);
    let u = space(&[(0., 0.), (1000., 0.), (1000., 1000.)], &[]);
    assert!((t.overlap(&u) - 250_000.).abs() < 1., "{}", t.overlap(&u));
}

#[test]
fn the_inside_point_is_inside() {
    let u = space(
        &[
            (0., 0.),
            (1000., 0.),
            (1000., 3000.),
            (2000., 3000.),
            (2000., 0.),
            (3000., 0.),
            (3000., 4000.),
            (0., 4000.),
        ],
        &[],
    );
    let all = [house(), triangle(), ell(), four_way(), pod()]
        .iter()
        .flat_map(|w| found(w))
        .chain([u])
        .collect::<Vec<_>>();
    for s in all {
        assert!(s.contains(s.inside_point()), "{s:?}");
    }
}

#[test]
fn two_hundred_walls_are_quick() {
    let mut w = Vec::new();
    for i in 0..=10 {
        for j in 0..10 {
            let (a, b, c) = (i as f64 * 3000., j as f64 * 3000., (j + 1) as f64 * 3000.);
            w.push(((a, b), (a, c), 100.));
            w.push(((b, a), (c, a), 100.));
        }
    }
    let t = std::time::Instant::now();
    let s = found(&w);
    let ms = t.elapsed().as_millis();
    assert_eq!(s.len(), 100);
    assert!(ms < 500, "took {ms} ms");
}

/// Random walls, crossing and touching anyhow: two points in sight of each
/// other are in the same space, and no space reaches into a wall.
#[test]
fn any_walls_give_whole_spaces() {
    let mut seed = 7u64;
    let mut next = |n: u64| {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (seed >> 33) % n
    };
    let mut some = 0;
    for case in 0..60 {
        // half of them on a coarse grid, so ends meet and walls lie along others
        let step = if case % 2 == 0 { 1000 } else { 37 };
        let mut at = || (next(6000 / step) * step) as f64;
        let ends: Vec<_> = (0..14).map(|_| ((at(), at()), (at(), at()))).collect();
        let walls: Vec<W> = ends
            .into_iter()
            .enumerate()
            .map(|(i, (a, b))| (a, b, [100., 200., 300.][i % 3]))
            .collect();
        let outlines = wall_outlines(&lines(&walls));
        let rings: Vec<Space> = outlines
            .iter()
            .map(|o| Space {
                outer: o.polygon(),
                holes: vec![],
            })
            .collect();
        let s = spaces(&outlines);
        some += s.len();
        let home = |p: Point| s.iter().position(|s| s.contains(p));
        for _ in 0..50 {
            let p = Point::new(next(6000) as f64 + 0.5, next(6000) as f64 + 0.5);
            let q = p + kurbo::Vec2::new(next(400) as f64 - 200., next(400) as f64 - 200.);
            if rings.iter().any(|r| r.contains(p)) {
                assert_eq!(home(p), None, "case {case}: {p:?} is wall, {walls:?}");
                continue;
            }
            // in sight: nothing within 5 mm of the line between them
            let n = 60;
            let clear = (0..=n).all(|i| {
                let c = p.lerp(q, i as f64 / n as f64);
                [(0., 0.), (5., 0.), (-5., 0.), (0., 5.), (0., -5.)]
                    .iter()
                    .all(|d| {
                        !rings
                            .iter()
                            .any(|r| r.contains(c + kurbo::Vec2::new(d.0, d.1)))
                    })
            });
            if clear {
                let small = |p| home(p).is_none();
                if home(p) != home(q) {
                    // only a space too small to count may differ, never here
                    panic!(
                        "case {case}: {p:?} {q:?} {} {} {walls:?}",
                        small(p),
                        small(q)
                    );
                }
            }
        }
    }
    assert!(some > 60, "only {some} spaces");
}

/// Areas in m², to 0.01, largest first.
fn sizes(walls: &[W]) -> Vec<f64> {
    let m2 = |s: &Space| (s.area() / 1e4).round() / 100.;
    found(walls).iter().map(m2).collect()
}

#[test]
fn a_pocket_too_narrow_to_see_doesnt_lose_the_room() {
    let big = || ring(&[(0., 0.), (6500., 0.), (6500., 5500.), (0., 5500.)], 200.);
    // a wall lying on another, a hair out of line
    assert_eq!(
        sizes(&with(big(), &[((0., 0.), (-0.5, 2500.), 200.)])),
        [33.39]
    );
    // a dividing wall in two parts, end to end
    let parts = |from: f64, gap: f64| {
        with(
            big(),
            &[
                ((from, 1500.), (4000., 1500.), 100.),
                ((4000. + gap, 1500.), (6500., 1500.), 200.),
            ],
        )
    };
    for gap in [0.05, 0.3, 0.5, 1.] {
        assert_eq!(sizes(&parts(0., gap)).len(), 2, "{gap}");
    }
    assert_eq!(sizes(&parts(0., 5.)).len(), 1);
    // the same, not reaching the far side: one room, without the wall's floor
    let whole = 6.3 * 5.3;
    let free = sizes(&parts(500., 1.));
    assert_eq!(free.len(), 1);
    assert!(
        (free[0] - (whole - 3.5 * 0.1 - 2.4 * 0.2)).abs() < 0.011,
        "{free:?}"
    );
}

/// Slanted walls ending near one another, a hair to a few mm apart: the house
/// always has its floor, less the walls standing in it.
#[test]
fn near_misses_never_lose_floor() {
    let mut seed = 5u64;
    let mut next = |lo: f64, hi: f64| {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        lo + (hi - lo) * ((seed >> 33) % 100_000) as f64 / 1e5
    };
    for i in 0..400 {
        let a = (next(800., 5700.), next(800., 4700.));
        let b = (next(800., 5700.), next(800., 4700.));
        let (vx, vy) = (b.0 - a.0, b.1 - a.1);
        let l = vx.hypot(vy).max(1.);
        // the second starts beside the first, a small gap away
        let gap = 100. + next(-0.5, 3.);
        let t = next(0.1, 0.9);
        let c = (a.0 + vx * t - vy / l * gap, a.1 + vy * t + vx / l * gap);
        let k = next(-0.02, 0.02);
        let d = (c.0 + (vx - vy * k) * 0.3, c.1 + (vy + vx * k) * 0.3);
        let walls = with(
            ring(&[(0., 0.), (6500., 0.), (6500., 5500.), (0., 5500.)], 200.),
            &[(a, b, 100.), (c, d, 100.)],
        );
        let got: f64 = found(&walls).iter().map(Space::area).sum();
        let most = 6300. * 5300.;
        let walls_floor = 1.3 * l * 100.;
        assert!(
            got < most - l * 90. && got > most - walls_floor - 40_000.,
            "{i}: {walls:?}: {got} of {most}"
        );
    }
}
