//! How walls meet: mitres, T-joins and square ends. y points down.

use loma_core::geometry::{Point, WallLine, WallOutline, connected_run, wall_outlines, wall_tees};
use loma_core::model::ObjectId;
use uuid::Uuid;

fn p(x: f64, y: f64) -> Point {
    Point::new(x, y)
}

fn id(n: u128) -> ObjectId {
    ObjectId(Uuid::from_u128(n))
}

fn wall(n: u128, a: (f64, f64), b: (f64, f64), thickness: f64) -> WallLine {
    WallLine {
        id: id(n),
        start: p(a.0, a.1),
        end: p(b.0, b.1),
        thickness,
    }
}

/// A point `len` mm from the origin at `deg` (0 = right, 90 = down).
fn polar(deg: f64, len: f64) -> (f64, f64) {
    let (s, c) = deg.to_radians().sin_cos();
    (c * len, s * len)
}

fn has(o: &WallOutline, x: f64, y: f64) -> bool {
    o.polygon().iter().any(|q| q.distance(p(x, y)) < 0.01)
}

fn area(o: &WallOutline) -> f64 {
    let q = o.polygon();
    (0..q.len())
        .map(|i| {
            let (a, b) = (q[i], q[(i + 1) % q.len()]);
            a.x * b.y - b.x * a.y
        })
        .sum::<f64>()
        .abs()
        / 2.0
}

fn inside(o: &WallOutline, q: Point) -> bool {
    let v = o.polygon();
    let mut hit = false;
    for i in 0..v.len() {
        let (a, b) = (v[i], v[(i + 1) % v.len()]);
        if (a.y > q.y) != (b.y > q.y) && q.x < (b.x - a.x) * (q.y - a.y) / (b.y - a.y) + a.x {
            hit = !hit;
        }
    }
    hit
}

/// How many outlines cover a point.
fn cover(o: &[WallOutline], x: f64, y: f64) -> usize {
    o.iter().filter(|o| inside(o, p(x, y))).count()
}

#[test]
fn lone_wall_is_a_rectangle() {
    let o = wall_outlines(&[wall(1, (0., 0.), (4000., 0.), 300.)]);
    assert_eq!(o[0].polygon().len(), 4);
    for (x, y) in [(0., 150.), (4000., 150.), (4000., -150.), (0., -150.)] {
        assert!(has(&o[0], x, y), "{:?}", o[0]);
    }
    assert_eq!(o[0].run, (0., 4000.));
}

#[test]
fn right_angle_corner_mitres() {
    // along the top to the right, then down
    let o = wall_outlines(&[
        wall(1, (0., 0.), (4000., 0.), 300.),
        wall(2, (4000., 0.), (4000., 3000.), 300.),
    ]);
    for w in &o {
        assert!(has(w, 4150., -150.), "outside corner {w:?}");
        assert!(has(w, 3850., 150.), "inside corner {w:?}");
    }
    // nothing overlaps and nothing is left out
    assert!((area(&o[0]) + area(&o[1]) - (4150. * 300. + 2850. * 300.)).abs() < 1.);
}

#[test]
fn joins_dont_care_which_way_walls_were_drawn() {
    let o = wall_outlines(&[
        wall(1, (4000., 0.), (0., 0.), 300.),
        wall(2, (4000., 3000.), (4000., 0.), 300.),
    ]);
    for w in &o {
        assert!(has(w, 4150., -150.) && has(w, 3850., 150.), "{w:?}");
    }
}

#[test]
fn corners_at_other_angles_share_their_joint() {
    for deg in [30., 45., 60., 135., 150., 225., 315.] {
        let o = wall_outlines(&[
            wall(1, (0., 0.), (4000., 0.), 200.),
            wall(2, (0., 0.), polar(deg, 4000.), 200.),
        ]);
        // both corners sit on the line halfway between the walls
        let half = deg.to_radians() / 2.;
        let r = 100. / half.sin();
        for (x, y) in [
            (half.cos() * r, half.sin() * r),
            (-half.cos() * r, -half.sin() * r),
        ] {
            assert!(has(&o[0], x, y) && has(&o[1], x, y), "{deg}: {o:?}");
        }
        let total = area(&o[0]) + area(&o[1]);
        assert!((total - 2. * 4000. * 200.).abs() < 1., "{deg}: {total}");
    }
}

#[test]
fn nearly_straight_joins_have_no_spike_or_gap() {
    for deg in [179., 180., 181.] {
        let o = wall_outlines(&[
            wall(1, (0., 0.), (4000., 0.), 200.),
            wall(2, (0., 0.), polar(deg, 4000.), 200.),
        ]);
        for w in &o {
            for q in w.polygon() {
                assert!(q.x.abs() < 5. || q.x.abs() > 3900., "{deg}: {w:?}");
            }
        }
        assert!((area(&o[0]) + area(&o[1]) - 1_600_000.).abs() < 1., "{deg}");
    }
}

#[test]
fn very_sharp_corner_gets_a_square_end() {
    let o = wall_outlines(&[
        wall(1, (0., 0.), (4000., 0.), 200.),
        wall(2, (0., 0.), polar(5., 4000.), 200.),
    ]);
    for w in &o {
        assert!((area(w) - 800_000.).abs() < 1., "{w:?}");
        for q in w.polygon() {
            assert!(q.x > -101., "a spike: {w:?}");
        }
    }
}

#[test]
fn t_join_stops_flush_at_the_host_face() {
    let host = wall(1, (0., 0.), (6000., 0.), 300.);
    for end in [0., 150., -150., 60., 190.] {
        // drawn from the host's centre line, either face, between, or just
        // short of it (by less than its own half thickness)
        let o = wall_outlines(&[host, wall(2, (2000., end), (2000., 3000.), 100.)]);
        assert_eq!(o[0].polygon().len(), 4, "the host isn't cut");
        assert!((area(&o[0]) - 1_800_000.).abs() < 1.);
        assert!(
            has(&o[1], 1950., 150.) && has(&o[1], 2050., 150.),
            "{end}: {:?}",
            o[1]
        );
        assert!(
            (o[1].run.0 - (150. - end).max(0.)).abs() < 0.01,
            "{:?}",
            o[1].run
        );
    }
}

#[test]
fn slanted_t_join_is_cut_along_the_host() {
    let o = wall_outlines(&[
        wall(1, (0., 0.), (6000., 0.), 300.),
        wall(2, (3000., 0.), (5000., 2000.), 100.),
    ]);
    let on_face: Vec<_> = o[1]
        .polygon()
        .into_iter()
        .filter(|q| (q.y - 150.).abs() < 0.01)
        .collect();
    assert_eq!(on_face.len(), 2, "{:?}", o[1]);
}

#[test]
fn an_end_that_only_comes_near_a_wall_isnt_joined() {
    let o = wall_outlines(&[
        wall(1, (0., 0.), (6000., 0.), 300.),
        wall(2, (2000., 210.), (2000., 3000.), 100.),
    ]);
    assert!(has(&o[1], 1950., 210.), "{:?}", o[1]);
}

#[test]
fn two_walls_meeting_on_a_host_leave_no_hole() {
    let o = wall_outlines(&[
        wall(1, (0., 0.), (6000., 0.), 300.),
        wall(2, (3000., 0.), (1500., 3000.), 200.),
        wall(3, (3000., 0.), (4500., 3000.), 200.),
    ]);
    // all the way down the middle from the host to where they part
    for y in [100., 151., 160., 180., 200., 220.] {
        assert!(cover(&o, 3000.1, y) >= 1, "hole at {y}");
    }
}

#[test]
fn three_and_four_walls_at_one_corner_leave_no_hole() {
    for arms in [
        vec![0., 90., 180.],
        vec![0., 90., 180., 270.],
        vec![10., 130., 250.],
        vec![0., 45., 90.],
    ] {
        let walls: Vec<_> = arms
            .iter()
            .enumerate()
            .map(|(i, deg)| wall(i as u128 + 1, (0., 0.), polar(*deg, 3000.), 200.))
            .collect();
        let o = wall_outlines(&walls);
        for i in 0..36 {
            let (x, y) = polar(f64::from(i) * 10. + 3.3, 60.);
            assert_eq!(cover(&o, x, y), 1, "{arms:?} at {x:.0},{y:.0}: {o:?}");
        }
    }
}

#[test]
fn different_thicknesses_meet_face_to_face() {
    let o = wall_outlines(&[
        wall(1, (0., 0.), (4000., 0.), 300.),
        wall(2, (4000., 0.), (4000., 3000.), 100.),
    ]);
    for w in &o {
        assert!(has(w, 4050., -150.) && has(w, 3950., 150.), "{w:?}");
    }
    // in a straight line the thick one just steps down to the thin one
    let o = wall_outlines(&[
        wall(1, (0., 0.), (4000., 0.), 300.),
        wall(2, (4000., 0.), (8000., 30.), 100.),
    ]);
    assert!(
        has(&o[0], 4000., 150.) && has(&o[0], 4000., -150.),
        "{:?}",
        o[0]
    );
}

#[test]
fn ends_a_hair_apart_still_join() {
    let o = wall_outlines(&[
        wall(1, (0., 0.), (4000., 0.), 300.),
        wall(2, (4000.4, 0.3), (4000.4, 3000.), 300.),
    ]);
    assert!(
        has(&o[0], 4150.4, -150.) && has(&o[1], 4150.4, -150.),
        "{o:?}"
    );
}

#[test]
fn short_and_overlapping_walls_stay_sane() {
    let sets = [
        // a jog shorter than the walls are thick
        vec![
            wall(1, (0., 0.), (4000., 0.), 300.),
            wall(2, (4000., 0.), (4000., 200.), 300.),
            wall(3, (4000., 200.), (1000., 200.), 300.),
        ],
        // no length at all, twice the same wall, one inside another
        vec![
            wall(1, (0., 0.), (0., 0.), 300.),
            wall(2, (0., 0.), (4000., 0.), 300.),
            wall(3, (0., 0.), (4000., 0.), 300.),
            wall(4, (4000., 0.), (0., 0.), 300.),
            wall(5, (1000., 0.), (2000., 0.), 100.),
        ],
        vec![
            wall(1, (0., 0.), (f64::NAN, 0.), 300.),
            wall(2, (0., 0.), (4000., 0.), f64::NAN),
            wall(3, (0., 0.), (4000., 0.), 0.),
        ],
    ];
    for walls in sets {
        let o = wall_outlines(&walls);
        assert_eq!(o.len(), walls.len());
        for (o, w) in o.iter().zip(&walls) {
            assert_eq!(o.id, w.id);
            assert!(o.run.0 <= o.run.1, "{o:?}");
            let len = w.start.distance(w.end);
            if len.is_finite() && w.thickness.is_finite() {
                for q in o.polygon() {
                    let reach = len + 11. * w.thickness.max(300.);
                    assert!(q.distance(w.start) < reach, "{o:?}");
                }
            }
        }
    }
}

#[test]
fn a_jog_shorter_than_the_walls_are_thick_isnt_turned_inside_out() {
    let walls = [
        wall(1, (0., 0.), (4000., 0.), 300.),
        wall(2, (4000., 0.), (4000., 200.), 300.),
        wall(3, (4000., 200.), (1000., 200.), 300.),
    ];
    for (o, w) in wall_outlines(&walls).iter().zip(&walls) {
        let along = (w.end - w.start).normalize();
        for side in [o.left, o.right] {
            assert!((side[1] - side[0]).dot(along) > -0.01, "{o:?}");
        }
    }
}

#[test]
fn run_excludes_the_mitre() {
    let o = wall_outlines(&[
        wall(1, (0., 0.), (4000., 0.), 300.),
        wall(2, (4000., 0.), (4000., 3000.), 300.),
    ]);
    assert!((o[0].run.0, o[0].run.1) == (0., 3850.), "{:?}", o[0].run);
    assert!((o[1].run.0 - 150.).abs() < 0.01 && o[1].run.1 == 3000.);
}

#[test]
fn connected_run_follows_ends_and_tees() {
    let walls = [
        wall(1, (0., 0.), (4000., 0.), 300.),
        wall(2, (4000., 0.), (4000., 3000.), 300.),
        wall(3, (2000., 150.), (2000., 3000.), 100.), // tees into 1
        wall(4, (9000., 0.), (9000., 3000.), 300.),   // on its own
        wall(5, (4000., 3000.), (6000., 3000.), 300.),
    ];
    for from in [1, 2, 3, 5] {
        assert_eq!(
            connected_run(&walls, id(from)),
            [id(1), id(2), id(3), id(5)],
            "from {from}"
        );
    }
    assert_eq!(connected_run(&walls, id(4)), [id(4)]);
    assert!(connected_run(&walls, id(99)).is_empty());
}

#[test]
fn results_dont_depend_on_input_order() {
    let mut walls = vec![
        wall(1, (0., 0.), polar(0., 3000.), 300.),
        wall(2, (0.3, 0.), polar(90., 3000.), 200.),
        wall(3, (0., 0.4), polar(200., 3000.), 100.),
        wall(4, (1500., 0.), (1500., 2000.), 100.),
        wall(5, (0., 0.), polar(0., 2000.), 300.),
    ];
    let mut a = wall_outlines(&walls);
    walls.reverse();
    let mut b = wall_outlines(&walls);
    a.sort_by_key(|o| o.id);
    b.sort_by_key(|o| o.id);
    assert_eq!(a, b);
}

/// Speed on a big building (500 walls). `cargo test --release -- --ignored`.
#[test]
#[ignore = "timing: run in release"]
fn five_hundred_walls_are_quick() {
    let walls: Vec<_> = (0..500u32)
        .map(|i| {
            let (x, y) = (f64::from(i % 25) * 3000., f64::from(i / 25) * 3000.);
            let end = if i % 2 == 0 {
                (x + 3000., y)
            } else {
                (x, y + 3000.)
            };
            wall(u128::from(i) + 1, (x, y), end, 200.)
        })
        .collect();
    let t = std::time::Instant::now();
    for _ in 0..10 {
        assert_eq!(wall_outlines(&walls).len(), 500);
    }
    let each = t.elapsed() / 10;
    println!("500 walls: {each:?}");
    assert!(each.as_millis() < 10, "{each:?}");
}

#[test]
fn walls_on_both_sides_of_a_host_each_stop_at_their_face() {
    let o = wall_outlines(&[
        wall(1, (0., 0.), (6000., 0.), 300.),
        wall(2, (2000., 0.), (2000., 3000.), 100.),
        wall(3, (2000., 0.), (2000., -3000.), 100.),
    ]);
    for w in &o[1..] {
        assert_eq!(w.polygon().len(), 4, "{w:?}");
        for q in w.polygon() {
            assert!(q.y.abs() > 149.9, "inside the host: {w:?}");
        }
    }
}

#[test]
fn an_outline_can_be_cut_across() {
    let o = wall_outlines(&[
        wall(1, (0., 0.), (4000., 0.), 300.),
        wall(2, (4000., 0.), (4000., 3000.), 300.),
    ])[0];
    let size = |q: &[Point]| {
        let xs = q.iter().map(|p| p.x);
        (
            xs.clone().fold(f64::MAX, f64::min).round(),
            xs.fold(f64::MIN, f64::max).round(),
            q.len(),
        )
    };
    // the middle is a plain box; the last piece keeps the mitre
    assert_eq!(size(&o.slice(1000., 1800.)), (1000., 1800., 4));
    assert_eq!(size(&o.slice(1800., f64::INFINITY)), (1800., 4150., 4));
    // cut inside the mitre
    let q = o.slice(3900., 4000.);
    assert_eq!(size(&q), (3900., 4000., 4), "{q:?}");
    assert!(o.slice(5000., 6000.).is_empty());
}

#[test]
fn a_corner_that_misses_by_less_than_half_a_wall_is_closed() {
    for miss in [2., 50., 100., 140.] {
        let walls = [
            wall(1, (0., 0.), (5000., 0.), 300.),
            wall(2, (5000., miss), (5000., 4000.), 300.),
        ];
        let o = wall_outlines(&walls);
        assert!(
            has(&o[0], 5150., -150.) && has(&o[1], 5150., -150.),
            "{miss}"
        );
        assert!(has(&o[0], 4850., 150.) && has(&o[1], 4850., 150.), "{miss}");
        assert_eq!(connected_run(&walls, id(1)).len(), 2);
    }
    // further apart it's a gap someone drew
    let walls = [
        wall(1, (0., 0.), (5000., 0.), 300.),
        wall(2, (5000., 400.), (5000., 4000.), 300.),
    ];
    assert_eq!(connected_run(&walls, id(1)).len(), 1);
}

#[test]
fn a_near_miss_never_joins_a_short_walls_own_ends() {
    let walls = [wall(1, (0., 0.), (100., 0.), 300.)];
    let o = wall_outlines(&walls);
    assert_eq!(area(&o[0]).round(), 30_000.);
}

#[test]
fn tees_are_listed_with_their_host() {
    let house = [
        wall(1, (0., 0.), (5000., 0.), 300.),
        wall(2, (5000., 0.), (5000., 4000.), 300.),
        wall(3, (5000., 4000.), (0., 4000.), 300.),
        wall(4, (0., 4000.), (0., 0.), 300.),
    ];
    assert!(wall_tees(&house).is_empty());
    // one end on the centreline, the other at the face
    let mut walls = house.to_vec();
    walls.push(wall(5, (2500., 0.), (2500., 3850.), 100.));
    assert_eq!(wall_tees(&walls), [(id(5), 0, id(1)), (id(5), 1, id(3))]);
}
