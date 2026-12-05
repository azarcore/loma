//! The house in 3D: walls with real door and window openings, room floors,
//! and furniture as simple blocks.

use kurbo::Vec2;
use loma_core::geometry::{Point, Shape};
use loma_core::model::{Color, Document, Object, ObjectKind, OpeningKind};
use loma_core::query::clamp_at;
use loma_editor::house::segments;

use crate::{MeshBuilder, surfaces};

/// Height of room floors above the ground (m); furniture stands on it.
pub(crate) const FLOOR_M: f64 = 0.02;

pub(crate) const WALL_COLOR: Color = Color(236, 232, 224, 255);
pub(crate) const FURNITURE_COLOR: Color = Color(176, 160, 140, 255);

/// A box along `a`+`dir`·[from, to] (mm on the plan), `half` mm each side,
/// from `y0` to `y1` metres.
#[allow(clippy::too_many_arguments)]
fn wall_box(
    b: &mut MeshBuilder,
    a: Point,
    dir: Vec2,
    half: f64,
    from: f64,
    to: f64,
    y0: f64,
    y1: f64,
) {
    if to - from < 1e-6 || y1 - y0 < 1e-9 {
        return;
    }
    let n = Vec2::new(-dir.y, dir.x);
    let at = |along: f64, side: f64, y: f64| {
        let p = a + dir * along + n * (side * half);
        [p.x / 1000.0, y, p.y / 1000.0]
    };
    let (nx, nz) = (n.x, n.y);
    let (dx, dz) = (dir.x, dir.y);
    // long faces
    b.quad(
        at(from, 1.0, y0),
        at(to, 1.0, y0),
        at(to, 1.0, y1),
        at(from, 1.0, y1),
        [nx, 0.0, nz],
    );
    b.quad(
        at(to, -1.0, y0),
        at(from, -1.0, y0),
        at(from, -1.0, y1),
        at(to, -1.0, y1),
        [-nx, 0.0, -nz],
    );
    // ends (in a doorway these are its reveals)
    b.quad(
        at(from, -1.0, y0),
        at(from, 1.0, y0),
        at(from, 1.0, y1),
        at(from, -1.0, y1),
        [-dx, 0.0, -dz],
    );
    b.quad(
        at(to, 1.0, y0),
        at(to, -1.0, y0),
        at(to, -1.0, y1),
        at(to, 1.0, y1),
        [dx, 0.0, dz],
    );
    // top and underside (a lintel's underside shows)
    b.quad(
        at(from, 1.0, y1),
        at(to, 1.0, y1),
        at(to, -1.0, y1),
        at(from, -1.0, y1),
        [0.0, 1.0, 0.0],
    );
    b.quad(
        at(from, -1.0, y0),
        at(to, -1.0, y0),
        at(to, 1.0, y0),
        at(from, 1.0, y0),
        [0.0, -1.0, 0.0],
    );
}

/// A house wall with its doors and windows cut out. Each straight segment
/// runs half a thickness past its ends so corners close.
pub(crate) fn add_wall(b: &mut MeshBuilder, doc: &Document, wall: &Object) {
    let ObjectKind::Wall {
        shape,
        thickness,
        height,
    } = &wall.kind
    else {
        return;
    };
    let half = thickness.max(1.0) / 2.0;
    let top = height.max(1.0) / 1000.0;
    for (i, (a, e)) in segments(shape).into_iter().enumerate() {
        let len = a.distance(e);
        if len < 1e-6 {
            continue;
        }
        let dir = (e - a) / len;
        // (from, to, hole bottom m, hole top m)
        let mut holes: Vec<(f64, f64, f64, f64)> = doc
            .objects
            .iter()
            .filter_map(|o| match &o.kind {
                ObjectKind::Opening {
                    wall: w,
                    segment,
                    at,
                    width,
                    kind,
                } if *w == wall.id && *segment == i => {
                    let c = clamp_at(len, *at, *width)?;
                    let (lo, hi) = match kind {
                        OpeningKind::Door { height, .. } => (0.0, *height),
                        OpeningKind::Window { sill, head } => (*sill, *head),
                    };
                    let (lo, hi) = (
                        lo.clamp(0.0, *height) / 1000.0,
                        hi.clamp(0.0, *height) / 1000.0,
                    );
                    (hi > lo).then_some((c - width / 2.0, c + width / 2.0, lo, hi))
                }
                _ => None,
            })
            .collect();
        holes.sort_by(|x, y| x.0.total_cmp(&y.0));
        let mut start = -half;
        for (h0, h1, lo, hi) in holes {
            let h0 = h0.max(start);
            if h1 <= h0 {
                continue;
            }
            wall_box(b, a, dir, half, start, h0, 0.0, top);
            wall_box(b, a, dir, half, h0, h1, 0.0, lo);
            wall_box(b, a, dir, half, h0, h1, hi, top);
            start = h1;
        }
        wall_box(b, a, dir, half, start, len + half, 0.0, top);
    }
}

/// A room's floor, just above the ground.
pub(crate) fn add_floor(b: &mut MeshBuilder, shape: &Shape) -> Option<()> {
    surfaces::add_top(b, shape, FLOOR_M).map(|_| ())
}

/// A piece of furniture as a block on its (turned) footprint.
pub(crate) fn add_furniture(b: &mut MeshBuilder, kind: &ObjectKind) -> Option<()> {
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
        FLOOR_M,
        FLOOR_M + height.max(1.0) / 1000.0,
    )
}

#[cfg(test)]
mod tests {
    use super::WALL_COLOR;
    use crate::{MeshData, SurfaceKind, build};
    use loma_core::command::Command;
    use loma_core::geometry::{Point, Shape};
    use loma_core::model::{
        Document, DoorStyle, FloorFinish, Object, ObjectId, ObjectKind, OpeningKind,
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
                shape: Shape::polyline(&[Point::ZERO, Point::new(4000., 0.)], false),
                thickness: 200.,
                height: 2500.,
            },
        );
        if let Some(kind) = opening {
            add(
                &mut d,
                ObjectKind::Opening {
                    wall: w,
                    segment: 0,
                    at: 2000.,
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

    // the wall runs along x, so its long faces face ±z; ends are square and
    // run 100 mm past each end so corners close: 4.2 m long
    const SIDE: [f32; 3] = [0., 0., 1.];

    #[test]
    fn a_plain_wall() {
        let a = area_facing(&walls(&wall_doc(None, 0.)), SIDE);
        assert!(near(a, 2. * 4.2 * 2.5), "{a}");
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
        assert!(near(a, 2. * (4.2 * 2.5 - 0.8 * 2.1)), "{a}");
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
        assert!(near(a, 2. * (4.2 * 2.5 - 1.2 * 1.2)), "{a}");
    }

    #[test]
    fn a_room_has_a_floor_of_its_area() {
        let mut d = Document::new("g", 0);
        add(
            &mut d,
            ObjectKind::Room {
                shape: Shape::rect(Point::ZERO, 4000., 3000.),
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
}
