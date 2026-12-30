//! Stairs: their steps, their file, and the opening they cut in the floor above.

use loma_core::command::Command;
use loma_core::geometry::{Point, Shape, Space, StairPlan, stair_plan};
use loma_core::io::{from_json, to_json};
use loma_core::model::{
    Document, FloorFinish, Object, ObjectId, ObjectKind, StairStyle, Storey, StoreyId, TurnSide,
};
use loma_core::query::{
    SnapKind, SnapSettings, climb, floor_view, hit_test, room_floor, snap, stairs_of, stairwells,
    up_to,
};

const V5: &str = include_str!("fixtures/house_v5.loma.json");
const V6: &str = include_str!("fixtures/house_v6.loma.json");

/// A 2.50 m ceiling and the floor on top.
const CLIMB: f64 = 2800.0;

fn stairs(style: StairStyle, turn: TurnSide) -> ObjectKind {
    ObjectKind::Stairs {
        foot: Point::ZERO,
        rotation: 0.,
        style,
        turn,
        width: 900.,
        going: 250.,
        steps: None,
        turn_after: None,
    }
}

fn straight() -> ObjectKind {
    stairs(StairStyle::Straight, TurnSide::Right)
}

/// `kind` with its numbers changed.
fn with(
    mut kind: ObjectKind,
    f: impl FnOnce(&mut Point, &mut f64, &mut f64, &mut Option<u32>, &mut Option<u32>),
) -> ObjectKind {
    if let ObjectKind::Stairs {
        foot,
        rotation,
        going,
        steps,
        turn_after,
        ..
    } = &mut kind
    {
        f(foot, rotation, going, steps, turn_after);
    }
    kind
}

fn plan(kind: &ObjectKind) -> StairPlan {
    stair_plan(kind, CLIMB).unwrap()
}

fn area(ring: &[Point]) -> f64 {
    let n = ring.len();
    (0..n)
        .map(|i| ring[i].to_vec2().cross(ring[(i + 1) % n].to_vec2()))
        .sum::<f64>()
        .abs()
        / 2.
}

/// Smallest x and y, and size.
fn bounds(ring: &[Point]) -> (f64, f64, f64, f64) {
    let f = |v: fn(&Point) -> f64| {
        let all = || ring.iter().map(v);
        (
            all().fold(f64::MAX, f64::min),
            all().fold(f64::MIN, f64::max),
        )
    };
    let ((x0, x1), (y0, y1)) = (f(|p| p.x), f(|p| p.y));
    (x0, y0, x1 - x0, y1 - y0)
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.001
}

fn same_box(ring: &[Point], want: (f64, f64, f64, f64)) {
    let b = bounds(ring);
    assert!(
        near(b.0, want.0) && near(b.1, want.1) && near(b.2, want.2) && near(b.3, want.3),
        "{b:?} is not {want:?}"
    );
}

fn house(ground: Option<f64>, above: &[f64]) -> Document {
    let mut d = Document::new("House", 0);
    let storeys = above
        .iter()
        .map(|c| Storey {
            id: StoreyId::new(),
            name: String::new(),
            ceiling: *c,
        })
        .collect();
    d.apply(
        Command::SetStoreys {
            ground_ceiling: ground,
            storeys,
        },
        0,
    )
    .unwrap();
    d
}

fn add(d: &mut Document, floor: Option<StoreyId>, kind: ObjectKind) -> ObjectId {
    let mut object = Object::new("x", kind, d.layers[0].id);
    object.storey = floor;
    let (id, index) = (object.id, d.objects.len());
    d.apply(Command::Insert { object, index }, 0).unwrap();
    id
}

fn wall(height: f64) -> ObjectKind {
    ObjectKind::Wall {
        start: Point::ZERO,
        end: Point::new(4000., 0.),
        thickness: 300.,
        height,
    }
}

#[test]
fn stairs_reach_the_next_floor() {
    let p = plan(&straight());
    assert_eq!(p.steps, 15);
    assert!(near(p.rise, 186.6667));
    assert_eq!(p.treads.len(), 14);
    assert!(near(p.treads[0].top, 186.6667));
    assert!(near(p.treads[13].top, 2613.3333));
    same_box(&p.outline, (-450., -3500., 900., 3500.));
    same_box(&p.treads[0].outline, (-450., -250., 900., 250.));
    assert_eq!(p.walk, [Point::ZERO, Point::new(0., -3500.)]);
    // turned a quarter: they go right
    let turned = with(straight(), |_, r, _, _, _| *r = 90.);
    same_box(&plan(&turned).outline, (0., -450., 3500., 900.));
    assert!(stair_plan(&wall(2500.), CLIMB).is_none());
}

#[test]
fn more_ceiling_more_steps() {
    let mut d = house(Some(2500.), &[2500.]);
    let id = add(&mut d, None, straight());
    let of = |d: &Document| stairs_of(d, d.object(id).unwrap()).unwrap();
    assert_eq!(of(&d).steps, 15);
    d.ground_ceiling = Some(2800.);
    let p = of(&d);
    assert_eq!(p.steps, 17);
    same_box(&p.outline, (-450., -4000., 900., 4000.));
}

#[test]
fn an_l_turns_on_a_landing() {
    let right = plan(&stairs(StairStyle::L, TurnSide::Right));
    assert_eq!(right.treads.len(), 14);
    same_box(&right.treads[7].outline, (-450., -2650., 900., 900.));
    // up 2650 along the outer side, then 2400 along the other
    same_box(&right.outline, (-450., -2650., 2400., 2650.));
    same_box(&right.treads[13].outline, (1700., -2650., 250., 900.));
    let left = plan(&stairs(StairStyle::L, TurnSide::Left));
    for (l, r) in left.treads.iter().zip(&right.treads) {
        let (x, y, w, h) = bounds(&r.outline);
        same_box(&l.outline, (-x - w, y, w, h));
        assert_eq!(l.top, r.top);
    }
    let early = with(stairs(StairStyle::L, TurnSide::Right), |_, _, _, _, t| {
        *t = Some(3)
    });
    same_box(&plan(&early).outline, (-450., -1650., 3400., 1650.));
    // there's a step on both sides of the turn, whatever was typed
    for (typed, before) in [(0, 1), (500, 12)] {
        let k = with(stairs(StairStyle::L, TurnSide::Right), |_, _, _, _, t| {
            *t = Some(typed)
        });
        let p = plan(&k);
        assert_eq!(p.treads.len(), 14);
        let deep = f64::from(before) * 250. + 900.;
        assert!(near(bounds(&p.outline).3, deep), "{typed}");
    }
}

#[test]
fn a_u_comes_back() {
    let p = plan(&stairs(StairStyle::U, TurnSide::Right));
    assert_eq!(p.treads.len(), 14);
    same_box(&p.outline, (-450., -2650., 1900., 2650.));
    same_box(&p.treads[7].outline, (-450., -2650., 1900., 900.));
    same_box(&p.treads[13].outline, (550., -500., 900., 250.));
    let end = *p.walk.last().unwrap();
    assert!(end.distance(Point::new(1000., -250.)) < 0.001, "{end:?}");
}

#[test]
fn treads_do_not_overlap() {
    for style in [StairStyle::Straight, StairStyle::L, StairStyle::U] {
        for turn in [TurnSide::Left, TurnSide::Right] {
            for deg in [0., 37., 90.] {
                let p = plan(&with(stairs(style, turn), |f, r, _, _, _| {
                    *f = Point::new(700., -300.);
                    *r = deg;
                }));
                let treads: f64 = p.treads.iter().map(|t| area(&t.outline)).sum();
                // the gap between the flights of a U belongs to the outline
                let gap = if style == StairStyle::U {
                    100. * 6. * 250.
                } else {
                    0.
                };
                let whole = area(&p.outline);
                assert!(
                    (treads + gap - whole).abs() < 1.,
                    "{style:?} {turn:?} {deg}: {treads} {whole}"
                );
                let ring = loma_core::geometry::Shape::polyline(&p.outline, true);
                for t in &p.treads {
                    let mid = t.outline[0].midpoint(t.outline[2]);
                    assert!(ring.contains(mid));
                    for q in &t.outline {
                        assert!(ring.contains(*q) || ring.distance_to(*q) < 0.001);
                    }
                }
            }
        }
    }
}

#[test]
fn typed_steps_win() {
    let of = |style, n| {
        plan(&with(stairs(style, TurnSide::Right), |_, _, _, s, _| {
            *s = Some(n)
        }))
    };
    let p = of(StairStyle::Straight, 13);
    assert_eq!(p.steps, 13);
    assert!(near(p.rise, 215.3846));
    assert_eq!(of(StairStyle::Straight, 0).steps, 3);
    assert_eq!(of(StairStyle::L, 0).steps, 4);
    assert_eq!(of(StairStyle::U, 0).treads.len(), 3);
    assert_eq!(of(StairStyle::Straight, 5000).steps, 40);
}

#[test]
fn steep() {
    let of = |steps, going| {
        let k = with(straight(), |_, _, g, s, _| {
            *g = going;
            *s = Some(steps);
        });
        plan(&k).steep(going)
    };
    assert!(of(13, 220.)); // 44.4°
    assert!(!of(15, 250.));
    assert!(of(15, 210.)); // not deep enough
    assert!(of(12, 400.)); // too high
}

#[test]
fn without_a_floor_above() {
    let mut d = Document::new("House", 0);
    assert_eq!(climb(&d, None), 2800.);
    add(&mut d, None, wall(2700.));
    assert_eq!(climb(&d, None), 3000.);
    // with a floor above, its ceiling says how far
    let mut d = house(Some(2600.), &[2500., 2400.]);
    let (first, top) = (d.storeys[0].id, d.storeys[1].id);
    add(&mut d, None, wall(2200.));
    add(&mut d, Some(top), wall(2700.));
    assert_eq!(climb(&d, None), 2900.);
    assert_eq!(climb(&d, Some(first)), 2800.);
    assert_eq!(climb(&d, Some(top)), 3000.);
    // looking at fewer floors doesn't change the stairs
    assert_eq!(climb(&up_to(&d, None), None), 2900.);
    assert_eq!(climb(&floor_view(&d, None), None), 2900.);
}

#[test]
fn files() {
    let version = |json: &str| {
        serde_json::from_str::<serde_json::Value>(json).unwrap()["schema_version"].clone()
    };
    let mut d = house(None, &[]);
    let id = add(&mut d, None, straight());
    let json = to_json(&d).unwrap();
    assert_eq!(version(&json), 6);
    assert!(!json.contains("turn_after"), "nothing typed, nothing saved");
    assert_eq!(from_json(&json).unwrap(), d);
    assert!(d.object(id).unwrap().kind.is_house());

    let v5 = to_json(&from_json(V5).unwrap()).unwrap();
    assert_eq!(version(&v5), 5);
    assert!(!v5.contains("stairs"));

    let d = from_json(V6).unwrap();
    assert_eq!(
        d.objects
            .iter()
            .filter(|o| matches!(o.kind, ObjectKind::Stairs { .. }))
            .count(),
        3
    );
    assert_eq!(from_json(&to_json(&d).unwrap()).unwrap(), d);

    let mut newer: serde_json::Value = serde_json::from_str(&json).unwrap();
    newer["schema_version"] = 7.into();
    assert!(from_json(&newer.to_string()).is_err());
}

#[test]
fn a_broken_file_is_repaired() {
    let mut d = Document::new("House", 0);
    add(&mut d, None, straight());
    let ObjectKind::Stairs {
        width,
        going,
        rotation,
        steps,
        ..
    } = &mut d.objects[0].kind
    else {
        unreachable!()
    };
    (*width, *going, *rotation, *steps) = (0., -5., 1e9, Some(4_000_000_000));
    // even before it is mended it is drawn within bounds
    assert_eq!(stairs_of(&d, &d.objects[0]).unwrap().treads.len(), 39);
    assert!(d.repair());
    let ObjectKind::Stairs {
        width,
        going,
        rotation,
        steps,
        ..
    } = d.objects[0].kind
    else {
        unreachable!()
    };
    assert_eq!((width, going, steps), (600., 150., Some(40)));
    assert!((0. ..360.).contains(&rotation));
    assert!(!d.repair());

    let bad = with(straight(), |f, _, _, _, _| f.x = f64::NAN);
    let object = Object::new("x", bad, d.layers[0].id);
    assert!(d.apply(Command::Insert { object, index: 0 }, 0).is_err());
}

#[test]
fn picked_by_its_outline() {
    let mut d = Document::new("House", 0);
    let id = add(&mut d, None, stairs(StairStyle::L, TurnSide::Right));
    assert_eq!(hit_test(&d, Point::new(0., -2200.), 1.), Some(id));
    assert_eq!(hit_test(&d, Point::new(1200., -600.), 1.), None);
    let s = SnapSettings {
        grid: None,
        objects: true,
        radius: 60.,
    };
    let r = snap(&d, Point::new(1930., -2620.), &s, &[]);
    assert_eq!(
        (r.kind, r.point),
        (SnapKind::Vertex, Point::new(1950., -2650.))
    );
    let e = snap(&d, Point::new(-480., -1000.), &s, &[]);
    assert_eq!(
        (e.kind, e.point),
        (SnapKind::Edge, Point::new(-450., -1000.))
    );
}

fn rect(x: f64, y: f64, w: f64, h: f64) -> Vec<Point> {
    [(x, y), (x + w, y), (x + w, y + h), (x, y + h)]
        .map(Point::from)
        .to_vec()
}

fn room() -> Space {
    Space {
        outer: rect(0., 0., 5000., 4000.),
        holes: Vec::new(),
    }
}

fn whole(spaces: &[Space]) -> f64 {
    spaces.iter().map(Space::area).sum()
}

#[test]
fn a_cut_inside_is_a_hole() {
    let left = room().without(&[rect(1000., 300., 900., 3500.)]);
    assert_eq!((left.len(), left[0].holes.len()), (1, 1));
    assert!((left[0].area() - 16_850_000.).abs() < 1.);
}

#[test]
fn a_cut_at_the_edge_is_a_notch() {
    // exactly on the edge, over it, and too close to see a gap
    for x in [0., -200., 0.4] {
        let w = if x == -200. { 1100. } else { 900. };
        let left = room().without(&[rect(x, 300., w, 3500.)]);
        assert_eq!((left.len(), left[0].holes.len()), (1, 0), "{x}");
        assert!(
            (left[0].area() - 16_850_000.).abs() < 1500.,
            "{x}: {}",
            left[0].area()
        );
    }
    // in the corner
    let left = room().without(&[rect(0., 500., 900., 3500.)]);
    assert_eq!((left.len(), left[0].outer.len()), (1, 6));
    assert!((left[0].area() - 16_850_000.).abs() < 1.);
}

#[test]
fn a_cut_across_makes_two() {
    let left = room().without(&[rect(1000., -100., 900., 4300.)]);
    assert_eq!(left.len(), 2);
    assert!((whole(&left) - 4100. * 4000.).abs() < 1.);
    assert!(left[0].area() > left[1].area());
}

#[test]
fn a_cut_over_everything_leaves_nothing() {
    assert!(room().without(&[rect(-10., -10., 5020., 4020.)]).is_empty());
    assert!(room().without(&[rect(0., 0., 5000., 4000.)]).is_empty());
}

#[test]
fn a_cut_beside_changes_nothing() {
    for cut in [rect(5000., 0., 900., 3500.), rect(9000., 0., 900., 3500.)] {
        assert_eq!(room().without(&[cut]), [room()]);
    }
    assert_eq!(room().without(&[]), [room()]);
}

#[test]
fn cuts_that_overlap_count_once() {
    let left = room().without(&[
        rect(1000., 500., 900., 2000.),
        rect(1500., 500., 900., 2000.),
    ]);
    assert!((whole(&left) - (20e6 - 1400. * 2000.)).abs() < 1.);
}

#[test]
fn a_cut_over_a_hole() {
    let mut r = room();
    r.holes.push(rect(1000., 1000., 1000., 1000.));
    let left = r.without(&[rect(1500., 1000., 1000., 1000.)]);
    assert!((whole(&left) - (20e6 - 1500. * 1000.)).abs() < 1.);
    // a turned one
    let turned = with(straight(), |f, r, _, _, _| {
        *f = Point::new(3000., 3800.);
        *r = 20.;
    });
    let left = r.without(&[plan(&turned).outline]);
    assert!(
        (whole(&left) - (19e6 - 900. * 3500.)).abs() < 1.,
        "{}",
        whole(&left)
    );
}

#[test]
fn wells_come_from_the_floor_below() {
    let mut d = house(Some(2500.), &[2500., 2500.]);
    let (first, second) = (d.storeys[0].id, d.storeys[1].id);
    add(&mut d, None, straight());
    let up = add(&mut d, Some(first), stairs(StairStyle::U, TurnSide::Left));
    // hidden or not, there's a hole in the floor
    d.layers[0].visible = false;
    assert!(stairwells(&d, None).is_empty());
    let wells = stairwells(&d, Some(first));
    assert_eq!(wells.len(), 1);
    same_box(&wells[0], (-450., -3500., 900., 3500.));
    let wells = stairwells(&d, Some(second));
    assert_eq!(
        wells,
        [stairs_of(&d, d.object(up).unwrap()).unwrap().outline]
    );
}

#[test]
fn a_room_without_its_stairwell() {
    let kind = ObjectKind::Room {
        shape: Shape::rect(Point::ZERO, 5000., 4000.),
        holes: vec![Shape::rect(Point::new(4000., 1000.), 500., 500.)],
        floor: FloorFinish::Wood,
        height: 2500.,
        seed: None,
    };
    let left = room_floor(&kind, &[rect(0., 0., 900., 3500.)]).unwrap();
    assert!((whole(&left) - 16_600_000.).abs() < 1.);
    // untouched, it stays exactly what it is
    assert_eq!(room_floor(&kind, &[]), None);
    assert_eq!(room_floor(&kind, &[rect(9000., 0., 900., 3500.)]), None);
    assert_eq!(room_floor(&wall(2500.), &[rect(0., 0., 900., 3500.)]), None);
}

#[test]
fn what_is_left_and_what_is_cut_make_the_room() {
    // the same made-up numbers every time
    let mut seed = 7u64;
    let mut next = |lo: f64, hi: f64| {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        lo + (seed >> 33) as f64 / (1u64 << 31) as f64 * (hi - lo)
    };
    let styles = [StairStyle::Straight, StairStyle::L, StairStyle::U];
    for i in 0..3000 {
        // an L-shaped room round a chimney
        let (w, d) = (next(3000., 7000.), next(3000., 7000.));
        let (x, y) = (next(1500., w - 500.), next(1500., d - 500.));
        let outer = [(0., 0.), (w, 0.), (w, y), (x, y), (x, d), (0., d)].map(Point::from);
        let room = Space {
            outer: outer.to_vec(),
            holes: vec![rect(500., 500., 600., 400.)],
        };
        // round numbers half of the time, so edges fall on edges
        let turned = next(0., 1.) < 0.5;
        let snap = |v: f64| if turned { v } else { (v / 100.).round() * 100. };
        let foot = Point::new(snap(next(-500., w)), snap(next(0., d + 500.)));
        let deg = if turned {
            next(0., 360.)
        } else {
            snap(next(0., 4.) * 9000. / 100.) * 0.9
        };
        let kind = with(stairs(styles[i % 3], TurnSide::Left), |f, r, _, _, _| {
            *f = foot;
            *r = deg;
        });
        let cut = plan(&kind).outline;
        let shared = room.overlap(&Space {
            outer: cut.clone(),
            holes: Vec::new(),
        });
        let left = room.without(&[cut]);
        // leftovers under 100 × 100 mm are let go
        let lost = room.area() - shared - whole(&left);
        assert!(
            (-10_050.0..40_000.).contains(&lost),
            "{i}: {lost} mm² off, {w} {d} {x} {y} {foot:?} {deg}"
        );
        for s in &left {
            assert!(
                room.overlap(s) > s.area() - 20_000.,
                "{i}: outside the room"
            );
        }
    }
}

#[test]
fn a_hair_from_the_edge_the_room_is_still_there() {
    use loma_core::geometry::Space;
    let ring = |x: f64, y: f64, w: f64, h: f64| {
        [(x, y), (x + w, y), (x + w, y + h), (x, y + h)]
            .map(Point::from)
            .to_vec()
    };
    let room = Space {
        outer: ring(0., 0., 6000., 4500.),
        holes: vec![],
    };
    let left = |cuts: &[Vec<Point>]| -> f64 {
        room.without(cuts).iter().map(Space::area).sum::<f64>() / 1e6
    };
    // up to twice as far as two points are still one, past all four edges
    for i in -40..=40 {
        let off = f64::from(i) * 0.005;
        for (x, y) in [
            (1550., off),
            (1550., 1000. + off),
            (off, 700.),
            (5100. + off, 700.),
        ] {
            let got = left(&[ring(x, y, 900., 3500.)]);
            assert!((got - 23.85).abs() < 0.02, "{off} at {x}, {y}: {got}");
            // and beside another
            let got = left(&[ring(x, y, 900., 3500.), ring(3000., 500., 900., 3500.)]);
            assert!(
                (got - 20.7).abs() < 0.03,
                "{off} at {x}, {y}: {got} with two"
            );
        }
        // two that share a side, or overlap by a hair
        let got = left(&[
            ring(1000., 500., 900., 3500.),
            ring(1900. + off, 500., 900., 3500.),
        ]);
        assert!((got - 20.7).abs() < 0.02, "{off}: {got} side by side");
    }
}

/// Two stairs side by side, out of line by a tenth of a millimetre.
#[test]
fn two_stairwells_a_hair_out_of_line_are_both_cut() {
    let r = Space {
        outer: rect(0., 0., 6000., 6000.),
        holes: Vec::new(),
    };
    for x in [0., 1000.] {
        let left = r.without(&[
            rect(x, 500., 900., 3000.),
            rect(x + 900., 500.1, 900., 3000.),
        ]);
        assert!((whole(&left) - 30.6e6).abs() < 6e4, "{x}: {}", whole(&left));
    }
}

/// Pairs of stairs side by side, touching or nearly, all over a room.
#[test]
fn stairwells_side_by_side_never_lose_the_floor() {
    let r = Space {
        outer: rect(0., 0., 6000., 6000.),
        holes: Vec::new(),
    };
    for x in [0., 0.05, 0.1, 350., 1000., 4200.] {
        for gap in [0., 0.05, 0.1, 0.11, 0.5] {
            for out in [-0.15, -0.1, -0.05, 0., 0.05, 0.1, 0.15, 1.] {
                let left = r.without(&[
                    rect(x, 500., 900., 3000.),
                    rect(x + 900. + gap, 500. + out, 900., 3000.),
                ]);
                let inside = 900. - (x + 1800. + gap - 6000.).max(0.);
                let want = 36e6 - 900. * 3000. - inside * 3000.;
                assert!(
                    (whole(&left) - want).abs() < 6e4,
                    "{x} {gap} {out}: {} of {want}",
                    whole(&left)
                );
            }
        }
    }
}

/// Three in a turned house: two leave a gap of almost exactly a millimetre,
/// and then a third is cut.
#[test]
fn a_third_stairwell_does_not_bring_back_the_floor() {
    let pts = |a: &[(f64, f64)]| a.iter().map(|p| Point::new(p.0, p.1)).collect::<Vec<_>>();
    let r = Space {
        outer: pts(&[
            (0.0, 0.0),
            (3683.637421703821, 4736.11817266242),
            (526.225306595541, 7191.876453798301),
            (-3157.41211510828, 2455.7582811358807),
        ]),
        holes: Vec::new(),
    };
    let left = r.without(&[
        pts(&[
            (-192.87436215115628, 403.38503991197365),
            (298.27729407601987, 1034.8674629336297),
            (-1675.1052778666553, 2569.716388643555),
            (-2166.2569340938317, 1938.2339656218992),
        ]),
        pts(&[
            (298.9701689491815, 1035.5954220053784),
            (790.1218251763576, 1667.0778450270343),
            (-1183.2607467663177, 3201.92677073696),
            (-1674.4124029934937, 2570.444347715304),
        ]),
        pts(&[
            (790.1569078680564, 1666.797186507222),
            (1281.3085640952327, 2298.2796095288786),
            (-692.0740078474423, 3833.128535238804),
            (-1183.2256640746186, 3201.6461122171477),
        ]),
    ]);
    assert!((whole(&left) - 18e6).abs() < 6e4, "{}", whole(&left));
}
