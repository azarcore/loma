//! The house in 3D: walls with real door and window openings, room floors,
//! and furniture as simple blocks.

use loma_core::geometry::{Point, Shape, WallOutline};
use loma_core::model::{Color, Document, FLOOR_MM, Object, ObjectKind, OpeningKind, StoreyId};
use loma_core::query::clamp_at;

use crate::{MeshBuilder, surfaces};

/// Height of room floors above the ground (m); furniture stands on it.
pub(crate) const FLOOR_M: f64 = 0.02;

pub(crate) const WALL_COLOR: Color = Color(236, 232, 224, 255);
pub(crate) const FURNITURE_COLOR: Color = Color(176, 160, 140, 255);

/// A piece of wall: `outline` (mm on the plan) from `y0` to `y1` metres, with
/// an underside when it hangs over an opening.
fn wall_piece(b: &mut MeshBuilder, outline: &[Point], y0: f64, y1: f64) {
    if outline.len() < 3 || y1 - y0 < 1e-9 {
        return;
    }
    let shape = Shape::polyline(outline, true);
    if surfaces::add_prism(b, &shape, y0, y1).is_some() && y0 > 0.0 {
        surfaces::add_underside(b, &shape, y0);
    }
}

/// A house wall with its joins (`joined`, its outline) and its doors and
/// windows cut out.
pub(crate) fn add_wall(b: &mut MeshBuilder, doc: &Document, wall: &Object, joined: &WallOutline) {
    let ObjectKind::Wall {
        start, end, height, ..
    } = &wall.kind
    else {
        return;
    };
    let len = start.distance(*end);
    // over the floor it stands on, up to the floor above
    let (foot, top) = doc.reach(wall.storey, height.max(1.0));
    let (foot, top) = (foot / 1000.0, top / 1000.0);
    let level = doc.level(wall.storey) / 1000.0;
    // (from, to, hole bottom m, hole top m)
    let mut holes: Vec<(f64, f64, f64, f64)> = doc
        .objects
        .iter()
        .filter_map(|o| match &o.kind {
            ObjectKind::Opening { on, width, kind } if on.wall == wall.id => {
                let c = clamp_at(len, on.at, *width)?;
                let (lo, hi) = match kind {
                    OpeningKind::Door { height, .. } => (0.0, *height),
                    OpeningKind::Window { sill, head } => (*sill, *head),
                };
                let (lo, hi) = (
                    (level + lo.max(0.0) / 1000.0).min(top),
                    (level + hi.max(0.0) / 1000.0).min(top),
                );
                (hi > lo).then_some((c - width / 2.0, c + width / 2.0, lo, hi))
            }
            _ => None,
        })
        .collect();
    holes.sort_by(|x, y| x.0.total_cmp(&y.0));
    let mut from = f64::NEG_INFINITY;
    for (h0, h1, lo, hi) in holes {
        let h0 = h0.max(from);
        if h1 <= h0 {
            continue;
        }
        wall_piece(b, &joined.slice(from, h0), foot, top);
        let over = joined.slice(h0, h1);
        wall_piece(b, &over, foot, lo);
        wall_piece(b, &over, hi, top);
        from = h1;
    }
    wall_piece(b, &joined.slice(from, f64::INFINITY), foot, top);
}

/// A room's floor without its holes: just above the ground, or a slab between
/// two floors when upstairs.
pub(crate) fn add_floor(
    b: &mut MeshBuilder,
    doc: &Document,
    storey: Option<StoreyId>,
    shape: &Shape,
    holes: &[Shape],
) -> Option<()> {
    let level = doc.level(storey);
    let top = level / 1000.0 + FLOOR_M;
    if storey.is_none() {
        return surfaces::add_top_with_holes(b, shape, holes, top);
    }
    surfaces::add_slab(b, shape, holes, (level - FLOOR_MM) / 1000.0, top)
}

/// A piece of furniture as a block on its (turned) footprint, standing at
/// `level` metres.
pub(crate) fn add_furniture(b: &mut MeshBuilder, kind: &ObjectKind, level: f64) -> Option<()> {
    let ObjectKind::Furniture {
        height,
        catalog_id,
        center,
        width,
        depth,
        rotation,
    } = kind
    else {
        return None;
    };
    let round = loma_editor::catalog::furniture_def(catalog_id)
        .is_some_and(|f| f.symbol == loma_editor::catalog::FurnitureSymbol::RoundTable);
    let outline: Vec<Point> = if round {
        let (sn, c) = rotation.to_radians().sin_cos();
        (0..24)
            .map(|i| {
                let t = std::f64::consts::TAU * i as f64 / 24.0;
                let (x, y) = (width / 2.0 * t.cos(), depth / 2.0 * t.sin());
                Point::new(center.x + x * c - y * sn, center.y + x * sn + y * c)
            })
            .collect()
    } else {
        kind.furniture_corners()?.to_vec()
    };
    surfaces::add_prism(
        b,
        &Shape::polyline(&outline, true),
        level + FLOOR_M,
        level + FLOOR_M + height.max(1.0) / 1000.0,
    )
}

#[cfg(test)]
mod tests {
    use super::WALL_COLOR;
    use crate::{MeshData, SurfaceKind, build};
    use loma_core::command::Command;
    use loma_core::geometry::{Point, Shape};
    use loma_core::model::{
        Document, DoorStyle, FloorFinish, Object, ObjectId, ObjectKind, OpeningKind, Storey,
        StoreyId,
    };

    fn add(d: &mut Document, kind: ObjectKind) -> ObjectId {
        let o = Object::new("x", kind, d.layers[0].id);
        let id = o.id;
        let index = d.objects.len();
        d.apply(Command::Insert { object: o, index }, 0).unwrap();
        id
    }

    fn wall_doc(opening: Option<OpeningKind>, width: f64) -> Document {
        let mut d = Document::new("g", 0);
        let w = add(
            &mut d,
            ObjectKind::Wall {
                start: Point::ZERO,
                end: Point::new(4000., 0.),
                thickness: 200.,
                height: 2500.,
            },
        );
        if let Some(kind) = opening {
            add(
                &mut d,
                ObjectKind::Opening {
                    on: loma_core::model::WallAnchor { wall: w, at: 2000. },
                    width,
                    kind,
                },
            );
        }
        d
    }

    /// Area (m²) of the triangles facing along `n` (either way).
    fn area_facing(m: &MeshData, n: [f32; 3]) -> f64 {
        m.indices
            .chunks(3)
            .filter(|t| {
                let k = m.normals[t[0] as usize];
                (k[0] * n[0] + k[1] * n[1] + k[2] * n[2]).abs() > 0.99
            })
            .map(|t| {
                let [a, b, c] = [t[0], t[1], t[2]].map(|i| m.positions[i as usize].map(f64::from));
                let (u, v) = (
                    [b[0] - a[0], b[1] - a[1], b[2] - a[2]],
                    [c[0] - a[0], c[1] - a[1], c[2] - a[2]],
                );
                let x = [
                    u[1] * v[2] - u[2] * v[1],
                    u[2] * v[0] - u[0] * v[2],
                    u[0] * v[1] - u[1] * v[0],
                ];
                (x[0] * x[0] + x[1] * x[1] + x[2] * x[2]).sqrt() / 2.0
            })
            .sum()
    }

    fn walls(d: &Document) -> MeshData {
        build(d)
            .meshes
            .into_iter()
            .find(|m| m.kind == SurfaceKind::HouseWall)
            .expect("a wall mesh")
    }

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() <= b * 0.01
    }

    // the wall runs along x, so its long faces face ±z
    const SIDE: [f32; 3] = [0., 0., 1.];

    #[test]
    fn a_plain_wall() {
        let a = area_facing(&walls(&wall_doc(None, 0.)), SIDE);
        assert!(near(a, 2. * 4.0 * 2.5), "{a}");
    }

    #[test]
    fn a_door_is_a_hole_from_the_floor() {
        let door = OpeningKind::Door {
            style: DoorStyle::Single,
            height: 2100.,
            flip_hinge: false,
            flip_side: false,
        };
        let m = walls(&wall_doc(Some(door), 800.));
        let a = area_facing(&m, SIDE);
        assert!(near(a, 2. * (4.0 * 2.5 - 0.8 * 2.1)), "{a}");
        // nothing stands in the doorway below the head
        assert!(
            !m.positions
                .iter()
                .any(|p| p[0] > 1.61 && p[0] < 2.39 && p[1] < 2.09 && p[1] > 0.01)
        );
    }

    #[test]
    fn a_window_is_a_hole_between_sill_and_head() {
        let window = OpeningKind::Window {
            sill: 900.,
            head: 2100.,
        };
        let a = area_facing(&walls(&wall_doc(Some(window), 1200.)), SIDE);
        assert!(near(a, 2. * (4.0 * 2.5 - 1.2 * 1.2)), "{a}");
    }

    #[test]
    fn a_room_has_a_floor_of_its_area() {
        let mut d = Document::new("g", 0);
        add(
            &mut d,
            ObjectKind::Room {
                shape: Shape::rect(Point::ZERO, 4000., 3000.),
                holes: vec![],
                floor: FloorFinish::Tile,
                height: 2500.,
                seed: None,
            },
        );
        let s = build(&d);
        let f = s
            .meshes
            .iter()
            .find(|m| m.kind == SurfaceKind::Floor)
            .expect("a floor");
        assert!(near(crate::tests::tri_area(f), 12.0));
        assert_eq!(
            f.color,
            crate::rgba(loma_editor::house::floor_color(FloorFinish::Tile))
        );
        let w = walls(&wall_doc(None, 0.));
        assert_eq!(w.color, crate::rgba(WALL_COLOR));
    }

    #[test]
    fn furniture_stands_on_its_turned_footprint() {
        let mut d = Document::new("g", 0);
        add(
            &mut d,
            ObjectKind::Furniture {
                catalog_id: "sofa-3".into(),
                center: Point::new(1000., 1000.),
                width: 2000.,
                depth: 1000.,
                height: 800.,
                rotation: 90.,
            },
        );
        let s = build(&d);
        let m = s
            .meshes
            .iter()
            .find(|m| m.kind == SurfaceKind::Furniture)
            .expect("furniture");
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        for p in &m.positions {
            for i in 0..3 {
                lo[i] = lo[i].min(p[i]);
                hi[i] = hi[i].max(p[i]);
            }
        }
        let close = |a: f32, b: f32| (a - b).abs() < 1e-3;
        assert!(close(lo[0], 0.5) && close(hi[0], 1.5), "{lo:?} {hi:?}");
        assert!(close(lo[2], 0.0) && close(hi[2], 2.0), "{lo:?} {hi:?}");
        assert!(close(hi[1], 0.8 + crate::house::FLOOR_M as f32), "{hi:?}");
    }

    fn piece(a: (f64, f64), b: (f64, f64), thickness: f64) -> ObjectKind {
        ObjectKind::Wall {
            start: Point::new(a.0, a.1),
            end: Point::new(b.0, b.1),
            thickness,
            height: 2500.,
        }
    }

    fn wall_meshes(d: &Document) -> Vec<MeshData> {
        let mut m = build(d).meshes;
        m.retain(|m| m.kind == SurfaceKind::HouseWall);
        m
    }

    /// Whether any corner of the mesh is at (x, z) metres.
    fn has(m: &MeshData, x: f64, z: f64) -> bool {
        m.positions
            .iter()
            .any(|p| (f64::from(p[0]) - x).hypot(f64::from(p[2]) - z) < 1e-4)
    }

    #[test]
    fn a_mitred_corner_has_no_gap_or_overlap() {
        let mut d = Document::new("g", 0);
        add(&mut d, piece((0., 0.), (4000., 0.), 300.));
        add(&mut d, piece((4000., 0.), (4000., 3000.), 300.));
        let m = wall_meshes(&d);
        for w in &m {
            assert!(has(w, 4.15, -0.15) && has(w, 3.85, 0.15));
        }
        // the tops together are exactly the L on the plan
        let top: f64 = m.iter().map(|w| area_facing(w, [0., 1., 0.])).sum();
        assert!((top - (4.15 * 0.3 + 2.85 * 0.3)).abs() < 1e-4, "{top}");
    }

    #[test]
    fn a_t_joined_wall_stops_at_the_other_walls_face() {
        let mut d = Document::new("g", 0);
        add(&mut d, piece((0., 0.), (6000., 0.), 300.));
        add(&mut d, piece((2000., 0.), (2000., 3000.), 100.));
        let m = wall_meshes(&d);
        let z = m[1].positions.iter().map(|p| p[2]).fold(f32::MAX, f32::min);
        assert!((z - 0.15).abs() < 1e-4, "{z}");
    }

    #[test]
    fn a_window_by_a_mitred_corner_keeps_the_mitre() {
        let mut d = Document::new("g", 0);
        let w = add(&mut d, piece((0., 0.), (4000., 0.), 300.));
        add(&mut d, piece((4000., 0.), (4000., 3000.), 300.));
        add(
            &mut d,
            ObjectKind::Opening {
                on: loma_core::model::WallAnchor { wall: w, at: 3250. },
                width: 1200.,
                kind: OpeningKind::Window {
                    sill: 900.,
                    head: 2100.,
                },
            },
        );
        let m = &wall_meshes(&d)[0];
        assert!(has(m, 4.15, -0.15) && has(m, 3.85, 0.15));
        // outside face 4.15 m, inside 3.85 m, less the window on both
        let a = area_facing(m, SIDE);
        assert!(near(a, (4.15 + 3.85) * 2.5 - 2. * 1.2 * 1.2), "{a}");
        // the window's underside of the lintel is closed
        let down = m.normals.iter().filter(|n| n[1] < -0.9).count();
        assert!(down >= 3);
    }

    #[test]
    fn the_floor_has_its_holes() {
        let mut b = crate::MeshBuilder::default();
        let hole = Shape::rect(Point::new(1500., 1250.), 1000., 500.);
        crate::house::add_floor(
            &mut b,
            &Document::new("g", 0),
            None,
            &Shape::rect(Point::ZERO, 4000., 3000.),
            &[hole],
        )
        .unwrap();
        let at = |i: u32| b.positions[i as usize];
        let area: f32 = b
            .indices
            .chunks(3)
            .map(|t| {
                let [p, q, r] = [at(t[0]), at(t[1]), at(t[2])];
                ((q[0] - p[0]) * (r[2] - p[2]) - (r[0] - p[0]) * (q[2] - p[2])).abs() / 2.0
            })
            .sum();
        assert!((area - 11.5).abs() < 1e-3, "{area}");
    }

    /// Lowest and highest point (m).
    fn span(m: &MeshData) -> (f32, f32) {
        let ys = m.positions.iter().map(|p| p[1]);
        (
            ys.clone().fold(f32::MAX, f32::min),
            ys.fold(f32::MIN, f32::max),
        )
    }

    fn same_span(a: (f32, f32), b: (f32, f32)) -> bool {
        (a.0 - b.0).abs() < 1e-4 && (a.1 - b.1).abs() < 1e-4
    }

    fn wall(x: f64, height: f64) -> ObjectKind {
        ObjectKind::Wall {
            start: Point::new(x, 0.),
            end: Point::new(x + 4000., 0.),
            thickness: 200.,
            height,
        }
    }

    /// `ground` on the ground, `upstairs` on a first floor; ceilings 2.50 m.
    fn stacked(ground: Vec<ObjectKind>, upstairs: Vec<ObjectKind>) -> Document {
        let mut d = Document::new("g", 0);
        ground.into_iter().for_each(|k| {
            add(&mut d, k);
        });
        let id = StoreyId::new();
        let storeys = vec![Storey {
            id,
            name: String::new(),
            ceiling: 2500.,
        }];
        let ground_ceiling = Some(2500.);
        d.apply(
            Command::SetStoreys {
                ground_ceiling,
                storeys,
            },
            0,
        )
        .unwrap();
        for k in upstairs {
            let on = add(&mut d, k);
            d.objects.iter_mut().find(|o| o.id == on).unwrap().storey = Some(id);
        }
        d
    }

    fn of(d: &Document, kind: SurfaceKind) -> Vec<MeshData> {
        let all = build(d).meshes.into_iter();
        all.filter(|m| m.kind == kind).collect()
    }

    #[test]
    fn floors_stand_on_each_other() {
        let sofa = loma_editor::catalog::furniture_def("sofa-3").unwrap();
        let mut d = stacked(
            vec![wall(0., 2500.)],
            vec![wall(0., 2500.), sofa.kind_at(Point::new(2000., 2000.))],
        );
        let walls = of(&d, SurfaceKind::HouseWall);
        assert!(same_span(span(&walls[0]), (0., 2.5)));
        assert!(same_span(span(&walls[1]), (2.5, 5.3)));
        assert!((span(&of(&d, SurfaceKind::Furniture)[0]).0 - 2.82).abs() < 1e-4);
        // a window's sill is measured from its own floor
        let (w, storey) = (d.objects[1].id, d.objects[1].storey);
        let kind = OpeningKind::Window {
            sill: 900.,
            head: 2100.,
        };
        let on = loma_core::model::WallAnchor { wall: w, at: 2000. };
        add(
            &mut d,
            ObjectKind::Opening {
                on,
                width: 1000.,
                kind,
            },
        );
        d.objects.last_mut().unwrap().storey = storey;
        let ys: Vec<f32> = of(&d, SurfaceKind::HouseWall)[1]
            .positions
            .iter()
            .filter(|p| p[0] > 1.6 && p[0] < 2.4 || (p[0] - 1.5).abs() < 1e-3)
            .map(|p| p[1])
            .collect();
        for want in [2.5, 3.7, 4.9, 5.3] {
            assert!(ys.iter().any(|y| (y - want).abs() < 1e-4), "{want}");
        }
    }

    #[test]
    fn a_door_upstairs_has_the_floor_under_it() {
        let mut d = stacked(vec![], vec![wall(0., 2500.)]);
        let (w, storey) = (d.objects[0].id, d.objects[0].storey);
        let on = loma_core::model::WallAnchor { wall: w, at: 2000. };
        let kind = OpeningKind::Door {
            style: DoorStyle::Single,
            height: 2100.,
            flip_hinge: false,
            flip_side: false,
        };
        add(
            &mut d,
            ObjectKind::Opening {
                on,
                width: 1000.,
                kind,
            },
        );
        d.objects.last_mut().unwrap().storey = storey;
        // both faces: 4 × 2.8 m less a 1 × 2.1 m door
        let faces = area_facing(&of(&d, SurfaceKind::HouseWall)[0], [0., 0., 1.]);
        assert!((faces - 2. * (4. * 2.8 - 2.1)).abs() < 1e-3, "{faces}");
    }

    #[test]
    fn an_upper_floor_is_a_slab() {
        let room = |holes| ObjectKind::Room {
            shape: Shape::rect(Point::ZERO, 4000., 3000.),
            holes,
            floor: FloorFinish::Wood,
            height: 2500.,
            seed: None,
        };
        let hole = Shape::rect(Point::new(1000., 1000.), 1000., 500.);
        let d = stacked(vec![room(vec![])], vec![room(vec![hole])]);
        let floors = of(&d, SurfaceKind::Floor);
        assert!(same_span(span(&floors[0]), (0.02, 0.02)));
        assert!(same_span(span(&floors[1]), (2.5, 2.82)));
        // top and underside, both without the hole
        let flat = area_facing(&floors[1], [0., 1., 0.]);
        assert!((flat - 2. * 11.5).abs() < 1e-3, "{flat}");
        // the edges outside (14 m) and round the hole (3 m), 0.32 m high
        let sides = area_facing(&floors[1], [1., 0., 0.]) + area_facing(&floors[1], [0., 0., 1.]);
        assert!((sides - 17. * 0.32).abs() < 1e-3, "{sides}");
        // the hole's edges face into it
        let m = &floors[1];
        let at = (m.positions.iter().zip(&m.normals))
            .find(|(p, n)| (p[0] - 1.).abs() < 1e-4 && n[0].abs() > 0.9)
            .unwrap();
        assert!(at.1[0] > 0.9, "{:?}", at.1);
    }

    #[test]
    fn a_wall_never_passes_the_floor_above() {
        let d = stacked(vec![wall(0., 4000.)], vec![wall(0., 4000.)]);
        let walls = of(&d, SurfaceKind::HouseWall);
        assert!(same_span(span(&walls[0]), (0., 2.5)));
        assert!(
            same_span(span(&walls[1]), (2.5, 6.8)),
            "the top one is free"
        );
    }

    #[test]
    fn the_ground_floor_is_unchanged() {
        let text = include_str!("../../loma-core/tests/fixtures/house_v4.loma.json");
        let d = loma_core::io::from_json(text).unwrap();
        let got: Vec<(SurfaceKind, usize, f64)> = build(&d)
            .meshes
            .iter()
            .map(|m| {
                let sum: f64 = (m.positions.iter().zip(&m.normals))
                    .flat_map(|(p, n)| [p[0] + 2. * p[1] + 3. * p[2], n[0] + 5. * n[1] + 7. * n[2]])
                    .map(f64::from)
                    .sum();
                (m.kind, m.positions.len(), (sum * 100.).round() / 100.)
            })
            .collect();
        // as before there were floors
        use SurfaceKind::{Floor, Ground, HouseWall};
        let want = [
            (Ground, 6, 82.68),
            (HouseWall, 30, 252.13),
            (HouseWall, 30, 454.01),
            (HouseWall, 30, 502.47),
            (HouseWall, 30, 309.39),
            (HouseWall, 96, 1023.6),
            (Floor, 6, 74.04),
            (Floor, 6, 89.06),
        ];
        assert_eq!(got, want);
    }

    #[test]
    fn the_camera_sees_a_tall_house_whole() {
        let mut d = stacked(vec![wall(0., 2500.)], vec![wall(0., 2500.)]);
        let mut storeys = d.storeys.clone();
        for _ in 0..2 {
            storeys.push(Storey {
                id: StoreyId::new(),
                name: String::new(),
                ceiling: 2500.,
            });
        }
        let ground_ceiling = d.ground_ceiling;
        let up = Command::SetStoreys {
            ground_ceiling,
            storeys,
        };
        d.apply(up, 0).unwrap();
        let scene = build(&d);
        let c = scene.camera.unwrap();
        // the viewer looks 45 degrees high, 22.5 to each side of the middle
        let (back, up) = (c.pitch.cos(), c.pitch.sin());
        let top = 4.0 * 2.5 + 3.0 * 0.3;
        for (x, y, z) in [
            (0., top, -0.1),
            (4., top, -0.1),
            (0., 0., 0.1),
            (4., top, 0.1),
        ] {
            let (x, y, z) = (x - c.target[0], y - c.target[1], z - c.target[2]);
            let away = c.radius - (y * up + z * back);
            let high = (y * back - z * up).hypot(x);
            assert!(high < away * 22.5_f32.to_radians().tan(), "{x} {y} {z}");
        }
    }
}
