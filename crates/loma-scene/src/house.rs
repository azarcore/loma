//! The house in 3D: walls with real door and window openings, room floors,
//! and furniture as simple blocks.

use kurbo::Vec2;
use loma_core::geometry::{Point, Shape, StairPlan, WallOutline};
use loma_core::model::{Color, Document, FLOOR_MM, Object, ObjectKind, OpeningKind};
use loma_core::query::{clamp_at, room_floor};

use crate::furniture::PAINT;
use crate::{
    MeshBuilder, MeshData, Rgba, SurfaceKind, floor_kind, natural_color, surface_color, surfaces,
};

/// Height of room floors above the ground (m); furniture stands on it.
pub(crate) const FLOOR_M: f64 = 0.02;

pub(crate) const WALL_COLOR: Color = Color(236, 232, 224, 255);
pub(crate) const FURNITURE_COLOR: Color = Color(176, 160, 140, 255);
/// Oak, a little darker than a wooden floor so the steps stand out on it.
/// How far a step reaches below the top of the one before it (mm).
const STEP_DEPTH: f64 = 200.0;

/// A hole cut in a wall: where along it (mm), and from and to what height
/// (metres).
pub(crate) struct Hole<'a> {
    pub from: f64,
    pub to: f64,
    pub low: f64,
    pub high: f64,
    pub opening: &'a Object,
}

/// The holes a wall's doors and windows make, along the wall and never
/// overlapping.
pub(crate) fn holes<'a>(doc: &'a Document, wall: &Object) -> Vec<Hole<'a>> {
    let ObjectKind::Wall {
        start, end, height, ..
    } = &wall.kind
    else {
        return vec![];
    };
    let len = start.distance(*end);
    let top = doc.reach(wall.storey, height.max(1.0)).1 / 1000.0;
    let level = doc.level(wall.storey) / 1000.0;
    let mut holes: Vec<Hole> = (doc.objects.iter())
        .filter_map(|o| match &o.kind {
            ObjectKind::Opening { on, width, kind } if on.wall == wall.id => {
                let c = clamp_at(len, on.at, *width)?;
                let (lo, hi) = match kind {
                    OpeningKind::Door { height, .. } => (0.0, *height),
                    OpeningKind::Window { sill, head } => (*sill, *head),
                };
                let up = |mm: f64| (level + mm.max(0.0) / 1000.0).min(top);
                let (low, high) = (up(lo), up(hi));
                (high > low).then_some(Hole {
                    from: c - width / 2.0,
                    to: c + width / 2.0,
                    low,
                    high,
                    opening: o,
                })
            }
            _ => None,
        })
        .collect();
    holes.sort_by(|x, y| x.from.total_cmp(&y.from));
    let mut from = f64::NEG_INFINITY;
    holes.retain_mut(|h| {
        h.from = h.from.max(from);
        let left = h.to > h.from;
        from = from.max(h.to);
        left
    });
    holes
}

/// Heights closer together than this (metres) are the same.
const HAIR: f64 = 1e-9;
/// A wall is cut across at every height where a hole starts or ends, so its
/// pieces meet corner to corner. Not with more heights than this.
const MOST_ROWS: usize = 32;

/// A stretch of wall: its outline on the plan, and what is solid of it.
struct Stretch {
    outline: Vec<Point>,
    solid: Vec<(f64, f64)>,
}

impl Stretch {
    fn is_solid(&self, y: f64) -> bool {
        self.solid.iter().any(|(a, b)| *a < y && y < *b)
    }
}

/// A house wall with its joins (`joined`, its outline) and its doors and
/// windows cut out: one skin, with nothing inside it.
pub(crate) fn add_wall(b: &mut MeshBuilder, doc: &Document, wall: &Object, joined: &WallOutline) {
    let ObjectKind::Wall { height, .. } = &wall.kind else {
        return;
    };
    // over the floor it stands on, up to the floor above
    let (foot, top) = doc.reach(wall.storey, height.max(1.0));
    let (foot, top) = (foot / 1000.0, top / 1000.0);
    let holes = holes(doc, wall);
    let mut cuts = vec![f64::NEG_INFINITY];
    let mut stretches = vec![];
    let mut stretch = |from: f64, to: f64, solid: Vec<(f64, f64)>| {
        if to <= from {
            return;
        }
        let outline = joined.slice(from, to);
        let some = |(a, b): &(f64, f64)| outline.len() > 2 && b - a > HAIR;
        let solid = solid.into_iter().filter(some).collect();
        stretches.push(Stretch { outline, solid });
        cuts.push(to);
    };
    let mut from = f64::NEG_INFINITY;
    for h in &holes {
        stretch(from, h.from, vec![(foot, top)]);
        stretch(h.from, h.to, vec![(foot, h.low), (h.high, top)]);
        from = h.to;
    }
    stretch(from, f64::INFINITY, vec![(foot, top)]);

    let in_order = |mut ys: Vec<f64>| {
        ys.sort_by(f64::total_cmp);
        ys.dedup_by(|a, b| (*a - *b).abs() <= HAIR);
        ys
    };
    let ends = |s: &Stretch| {
        s.solid
            .iter()
            .flat_map(|(a, b)| [*a, *b])
            .collect::<Vec<_>>()
    };
    let rows = in_order(stretches.iter().flat_map(ends).collect());
    let few = rows.len() <= MOST_ROWS;
    let along = {
        let v = joined.end - joined.start;
        let way = v / v.hypot().max(1e-9);
        move |p: Point| (p - joined.start).dot(way)
    };
    for (i, s) in stretches.iter().enumerate() {
        if s.solid.is_empty() {
            continue;
        }
        let beside = [i.checked_sub(1), Some(i + 1)].map(|k| stretches.get(k?));
        let own = if few {
            rows.clone()
        } else {
            let near = beside.iter().flatten().flat_map(|n| ends(n));
            in_order(ends(s).into_iter().chain(near).collect())
        };
        let n = s.outline.len();
        let area: f64 = (0..n)
            .map(|k| {
                s.outline[k]
                    .to_vec2()
                    .cross(s.outline[(k + 1) % n].to_vec2())
            })
            .sum();
        for k in 0..n {
            let (p, q) = (s.outline[k], s.outline[(k + 1) % n]);
            let edge = q - p;
            if edge.hypot() < 1e-3 {
                continue;
            }
            // where it was cut it has a face only against a hole
            let cut = (0..2).find(|e| {
                [p, q]
                    .iter()
                    .all(|p| (along(*p) - cuts[i + e]).abs() < 1e-6)
            });
            let out = edge / edge.hypot() * area.signum();
            let out = [out.y, 0.0, -out.x];
            for y in own.windows(2) {
                let middle = (y[0] + y[1]) / 2.0;
                let hidden = cut
                    .and_then(|e| beside[e])
                    .is_some_and(|n| n.is_solid(middle));
                if !s.is_solid(middle) || hidden {
                    continue;
                }
                let at = |p: Point, y: f64| [p.x / 1000.0, y, p.y / 1000.0];
                b.quad(at(p, y[0]), at(q, y[0]), at(q, y[1]), at(p, y[1]), out);
            }
        }
        let shape = Shape::polyline(&s.outline, true);
        for (low, high) in &s.solid {
            let _ = surfaces::add_top(b, &shape, *high);
            if *low > 0.0 {
                let _ = surfaces::add_underside(b, &shape, *low);
            }
        }
    }
}

/// The part of an outline on the left of a wall's middle line, or the right.
fn half(outline: &[Point], start: Point, side: Vec2) -> Vec<Point> {
    let mut kept = vec![];
    for (i, a) in outline.iter().enumerate() {
        let b = outline[(i + 1) % outline.len()];
        let (da, db) = ((*a - start).dot(side), (b - start).dot(side));
        if da >= 0.0 {
            kept.push(*a);
        }
        if (da > 0.0 && db < 0.0) || (da < 0.0 && db > 0.0) {
            kept.push(a.lerp(b, da / (da - db)));
        }
    }
    kept
}

/// How far beyond a wall's face its room is looked for (mm).
const BESIDE: f64 = 20.0;

/// The floor in a wall's doorways: each half as the room on that side, or all
/// of it as the only room there is, or a stone step.
pub(crate) fn add_doorway_floors(
    doc: &Document,
    wall: &Object,
    joined: &WallOutline,
) -> Vec<MeshData> {
    let ObjectKind::Wall {
        start,
        end,
        thickness,
        ..
    } = &wall.kind
    else {
        return vec![];
    };
    let way = (*end - *start) / start.distance(*end).max(1e-9);
    let left = Vec2::new(-way.y, way.x);
    let level = doc.level(wall.storey) / 1000.0;
    let floor_at = |p: Point| {
        let rooms = (doc.objects.iter().rev())
            .filter(|o| o.storey == wall.storey)
            .filter(|o| doc.layer(o.layer).is_some_and(|l| l.visible));
        rooms.into_iter().find_map(|o| match &o.kind {
            ObjectKind::Room {
                shape,
                holes,
                floor,
                ..
            } if shape.contains(p) && !holes.iter().any(|h| h.contains(p)) => {
                let kind = floor_kind(*floor);
                Some((kind, surface_color(o, kind)))
            }
            _ => None,
        })
    };
    let mut made = vec![];
    for h in holes(doc, wall) {
        let ObjectKind::Opening {
            kind: OpeningKind::Door { .. },
            ..
        } = h.opening.kind
        else {
            continue;
        };
        let middle = *start + way * ((h.from + h.to) / 2.0);
        let out = left * (thickness / 2.0 + BESIDE);
        let beside = [floor_at(middle + out), floor_at(middle - out)];
        let step = natural_color(SurfaceKind::FloorStone).unwrap_or([0.7, 0.7, 0.7, 1.0]);
        let other = beside[0]
            .or(beside[1])
            .unwrap_or((SurfaceKind::FloorStone, step));
        let outline = joined.slice(h.from, h.to);
        for (side, floor) in [left, -left].into_iter().zip(beside) {
            let (kind, color) = floor.unwrap_or(other);
            let mut b = MeshBuilder::default();
            let shape = Shape::polyline(&half(&outline, *start, side), true);
            if surfaces::add_prism(&mut b, &shape, level, level + FLOOR_M).is_some() {
                made.push(b.finish(kind, color));
            }
        }
    }
    made
}

/// A room's floor without its holes and `wells`, where stairs come up through
/// it: just above the ground, or a slab between two floors when upstairs.
/// Nothing when it is open all over; None when it can't be filled.
pub(crate) fn add_floor(
    b: &mut MeshBuilder,
    doc: &Document,
    room: &Object,
    wells: &[Vec<Point>],
) -> Option<()> {
    let ObjectKind::Room { shape, holes, .. } = &room.kind else {
        return None;
    };
    let level = doc.level(room.storey);
    let top = level / 1000.0 + FLOOR_M;
    let mut part = |shape: &Shape, holes: &[Shape]| {
        if room.storey.is_none() {
            return surfaces::add_top_with_holes(b, shape, holes, top);
        }
        surfaces::add_slab(b, shape, holes, (level - FLOOR_MM) / 1000.0, top)
    };
    let Some(left) = room_floor(&room.kind, wells) else {
        return part(shape, holes);
    };
    let ring = |r: &Vec<Point>| Shape::polyline(r, true);
    left.iter().try_for_each(|s| {
        let holes: Vec<Shape> = s.holes.iter().map(ring).collect();
        part(&ring(&s.outer), &holes)
    })
}

/// How thick the board is that you step on (metres).
const TREAD_M: f64 = 0.04;

/// Stairs from the floor at `level` metres: every step a block, its underside
/// a little below the step before it, so from below they climb too. Boards in
/// the colour `tread` on white steps.
pub(crate) fn stairs(plan: &StairPlan, level: f64, tread: Rgba) -> Vec<MeshData> {
    let floor = level + FLOOR_M;
    let mut before = 0.0;
    let (mut boards, mut steps) = (MeshBuilder::default(), MeshBuilder::default());
    for t in &plan.treads {
        let shape = Shape::polyline(&t.outline, true);
        let bottom = floor + (before - STEP_DEPTH).max(0.0) / 1000.0;
        let top = floor + t.top / 1000.0;
        let board = (top - TREAD_M).max(bottom);
        let made = surfaces::add_prism(&mut boards, &shape, board, top);
        let under = surfaces::add_underside(&mut steps, &shape, bottom);
        if made.is_none() || under.is_none() {
            return vec![];
        }
        surfaces::add_sides(
            &mut steps,
            &surfaces::outline_m(&shape),
            bottom,
            board,
            true,
        );
        before = t.top;
    }
    if boards.is_empty() {
        return vec![];
    }
    vec![
        boards.finish(SurfaceKind::Stairs, tread),
        steps.finish(SurfaceKind::Painted, PAINT),
    ]
}

#[cfg(test)]
mod tests {
    use super::{PAINT, WALL_COLOR};
    use crate::{MeshData, SurfaceKind, build, rgba};
    use loma_core::command::Command;
    use loma_core::geometry::{Point, Shape};
    use loma_core::model::{
        Color, Document, DoorStyle, FloorFinish, Object, ObjectId, ObjectKind, OpeningKind,
        StairStyle, Storey, StoreyId, TurnSide,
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
            .find(|m| m.kind == SurfaceKind::FloorTile)
            .expect("a floor");
        assert!(near(crate::tests::tri_area(f), 12.0));
        assert_eq!(Some(f.color), crate::natural_color(SurfaceKind::FloorTile));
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
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        let parts = (s.meshes.iter()).filter(|m| m.kind != SurfaceKind::Ground);
        for p in parts.flat_map(|m| &m.positions) {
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
        let d = Document::new("g", 0);
        let kind = ObjectKind::Room {
            shape: Shape::rect(Point::ZERO, 4000., 3000.),
            holes: vec![hole],
            floor: FloorFinish::Wood,
            height: 2500.,
            seed: None,
        };
        let room = Object::new("", kind, d.layers[0].id);
        crate::house::add_floor(&mut b, &d, &room, &[]).unwrap();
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
        assert!((span(&of(&d, SurfaceKind::Timber)[0]).0 - 2.82).abs() < 1e-4);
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

    /// What each mesh is, how many corners it has, and a sum over them.
    fn meshes_of(text: &str) -> Vec<(SurfaceKind, usize, f64)> {
        build(&loma_core::io::from_json(text).unwrap())
            .meshes
            .iter()
            // without the land around it, and what stands in the openings
            .filter(|m| m.kind != SurfaceKind::Ground && m.lay.is_empty())
            .map(|m| {
                let sum: f64 = (m.positions.iter().zip(&m.normals))
                    .flat_map(|(p, n)| [p[0] + 2. * p[1] + 3. * p[2], n[0] + 5. * n[1] + 7. * n[2]])
                    .map(f64::from)
                    .sum();
                (m.kind, m.positions.len(), (sum * 100.).round() / 100.)
            })
            .collect()
    }

    #[test]
    fn the_house_without_stairs_is_unchanged() {
        let got = meshes_of(include_str!(
            "../../loma-core/tests/fixtures/house_v5.loma.json"
        ));
        use SurfaceKind::{Floor, FloorStone, FloorTile, HouseWall};
        let want = [
            (HouseWall, 30, 252.13),
            (HouseWall, 30, 454.01),
            (HouseWall, 30, 502.47),
            (HouseWall, 30, 309.39),
            (FloorTile, 30, 194.97), // the doorway
            (Floor, 30, 196.47),
            (HouseWall, 120, 1318.8),
            (FloorTile, 6, 74.04),
            (Floor, 6, 89.06),
            (FloorStone, 30, 265.47),
            (FloorStone, 30, 251.97),
            (HouseWall, 192, 2084.47),
            (HouseWall, 36, 681.67),
            (HouseWall, 36, 752.4),
            (HouseWall, 36, 507.09),
        ];
        assert_eq!(got, want);
    }

    #[test]
    fn the_ground_floor_is_unchanged() {
        let got = meshes_of(include_str!(
            "../../loma-core/tests/fixtures/house_v4.loma.json"
        ));
        // as on one floor
        use SurfaceKind::{Floor, FloorTile, HouseWall};
        let want = [
            (HouseWall, 30, 252.13),
            (HouseWall, 30, 454.01),
            (HouseWall, 30, 502.47),
            (HouseWall, 30, 309.39),
            (FloorTile, 30, 194.97), // the doorway
            (Floor, 30, 196.47),
            (HouseWall, 120, 1318.8),
            (FloorTile, 6, 74.04),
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

    fn stairs(foot: (f64, f64), style: StairStyle) -> ObjectKind {
        ObjectKind::Stairs {
            foot: Point::from(foot),
            rotation: 0.,
            style,
            turn: TurnSide::Right,
            width: 900.,
            going: 250.,
            steps: None,
            turn_after: None,
        }
    }

    fn floor_of(w: f64, h: f64) -> ObjectKind {
        ObjectKind::Room {
            shape: Shape::rect(Point::ZERO, w, h),
            holes: vec![],
            floor: FloorFinish::Wood,
            height: 2500.,
            seed: None,
        }
    }

    /// The heights at which a line straight up at (x, z) meets faces that lie
    /// flat: (height, faces up), lowest first.
    fn met(m: &MeshData, x: f64, z: f64) -> Vec<(f64, bool)> {
        let mut out: Vec<(f64, bool)> = (m.indices.chunks(3))
            .filter(|t| m.normals[t[0] as usize][1].abs() > 0.99)
            .filter(|t| {
                let p = [t[0], t[1], t[2]].map(|i| m.positions[i as usize].map(f64::from));
                let side = |a: [f64; 3], b: [f64; 3]| {
                    (b[0] - a[0]) * (z - a[2]) - (b[2] - a[2]) * (x - a[0])
                };
                let s = [side(p[0], p[1]), side(p[1], p[2]), side(p[2], p[0])];
                s.iter().all(|v| *v > 0.) || s.iter().all(|v| *v < 0.)
            })
            .map(|t| {
                let i = t[0] as usize;
                (f64::from(m.positions[i][1]), m.normals[i][1] > 0.)
            })
            .collect();
        out.sort_by(|a, b| a.0.total_cmp(&b.0));
        out
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-4
    }

    /// The stairs on floor `i`, boards and steps together.
    fn whole_stairs(d: &Document, i: usize) -> MeshData {
        let all = [SurfaceKind::Stairs, SurfaceKind::Painted].map(|k| of(d, k));
        assert_eq!(
            all.each_ref().map(Vec::len),
            [2.min(all[0].len()), all[0].len()]
        );
        let (mut m, steps) = (all[0][i].clone(), &all[1][i]);
        let base = m.positions.len() as u32;
        m.positions.extend(&steps.positions);
        m.normals.extend(&steps.normals);
        m.indices.extend(steps.indices.iter().map(|k| k + base));
        m
    }

    #[test]
    fn stairs_have_oak_treads() {
        let mut d = stacked(vec![stairs((2500., 3700.), StairStyle::L)], vec![]);
        for own in [None, Some(Color(1, 2, 3, 255))] {
            d.objects[0].style.fill = own;
            let plan = loma_core::query::stairs_of(&d, &d.objects[0]).unwrap();
            let (boards, steps) = (
                &of(&d, SurfaceKind::Stairs)[0],
                &of(&d, SurfaceKind::Painted)[0],
            );
            let area: f64 = (plan.treads.iter())
                .map(|t| Shape::polyline(&t.outline, true).area().abs() / 1e6)
                .sum();
            assert!(near(area_facing(boards, [0., 1., 0.]), area));
            assert_eq!(boards.color, own.map_or(crate::furniture::OAK, rgba));
            assert_eq!(steps.color, PAINT);
            for (i, t) in plan.treads.iter().enumerate() {
                let at = t.outline[0].lerp(t.outline[2], 0.4);
                let got = met(boards, at.x / 1000., at.y / 1000.);
                assert!(
                    got.len() == 1 && close(got[0].0, t.top / 1000. + 0.02),
                    "{i}"
                );
            }
        }
    }

    #[test]
    fn steps_climb_to_the_next_floor() {
        // 15 steps of 186.7 mm up 2.80 m: 14 to stand on, then the floor
        let rise = 2.8 / 15.;
        let up = |foot| stairs(foot, StairStyle::Straight);
        let mut d = stacked(vec![up((2500., 3700.))], vec![up((2500., 3700.))]);
        // give the upper floor's stairs somewhere to go
        let mut storeys = d.storeys.clone();
        storeys.push(Storey {
            id: StoreyId::new(),
            name: String::new(),
            ceiling: 2500.,
        });
        let ground_ceiling = d.ground_ceiling;
        let more = Command::SetStoreys {
            ground_ceiling,
            storeys,
        };
        d.apply(more, 0).unwrap();
        let m = [0, 1].map(|i| whole_stairs(&d, i));
        for (m, level) in m.iter().zip([0., 2.8]) {
            for i in 0..14 {
                let z = 3.7 - 0.25 * (f64::from(i) + 0.4);
                let top = met(m, 2.45, z).last().copied().unwrap();
                assert!(
                    top.1 && close(top.0, level + 0.02 + rise * f64::from(i + 1)),
                    "{i} {top:?}"
                );
            }
            assert!(met(m, 2.45, 0.1).is_empty() && met(m, 2.45, 3.8).is_empty());
            let (low, high) = span(m);
            assert!(close(low.into(), level + 0.02));
            assert!(close(high.into(), level + 0.02 + rise * 14.));
        }
        // a colour of its own is kept
        d.objects[0].style.fill = Some(Color(1, 2, 3, 255));
        assert_eq!(
            of(&d, SurfaceKind::Stairs)[0].color,
            rgba(Color(1, 2, 3, 255))
        );
    }

    #[test]
    fn each_step_is_solid() {
        let rise = 2.8 / 15.;
        for style in [StairStyle::Straight, StairStyle::L, StairStyle::U] {
            let d = stacked(vec![stairs((2500., 3700.), style)], vec![]);
            let plan = loma_core::query::stairs_of(&d, &d.objects[0]).unwrap();
            let m = &whole_stairs(&d, 0);
            for (i, t) in plan.treads.iter().enumerate() {
                let r = &t.outline;
                let at = r[0].lerp(r[2], 0.4);
                let got = met(m, at.x / 1000., at.y / 1000.);
                let under = (rise * i as f64 - 0.2).max(0.) + 0.02;
                assert_eq!(got.len(), 2, "{style:?} {i} {got:?}");
                assert!(close(got[0].0, under) && !got[0].1, "{style:?} {i} {got:?}");
                assert!(close(got[1].0, rise * (i + 1) as f64 + 0.02) && got[1].1);
            }
        }
    }

    #[test]
    fn the_slab_is_open_over_them() {
        for style in [StairStyle::Straight, StairStyle::L, StairStyle::U] {
            let d = stacked(
                vec![floor_of(6000., 4000.), stairs((2500., 3700.), style)],
                vec![floor_of(6000., 4000.)],
            );
            let floors = of(&d, SurfaceKind::Floor);
            assert_eq!(floors.len(), 2);
            let (ground, slab) = (&floors[0], &floors[1]);
            assert!(near(area_facing(ground, [0., 1., 0.]), 24.), "whole");
            let plan = loma_core::query::stairs_of(&d, &d.objects[1]).unwrap();
            for t in &plan.treads {
                let at = t.outline[0].lerp(t.outline[2], 0.4);
                assert!(
                    met(slab, at.x / 1000., at.y / 1000.).is_empty(),
                    "{style:?}"
                );
            }
            let round = Shape::polyline(&plan.outline, true);
            let (area, edge) = (round.area() / 1e6, round.length() / 1000.);
            let flat = area_facing(slab, [0., 1., 0.]);
            assert!((flat - 2. * (24. - area)).abs() < 1e-3, "{style:?} {flat}");
            // closed outside (20 m) and all round the opening
            let sides = area_facing(slab, [1., 0., 0.]) + area_facing(slab, [0., 0., 1.]);
            assert!(
                (sides - (20. + edge) * 0.32).abs() < 1e-3,
                "{style:?} {sides}"
            );
        }
    }

    #[test]
    fn a_room_cut_in_two_is_two_slabs() {
        // 3.50 m of stairs across a room 3.40 m deep
        let d = stacked(
            vec![stairs((2500., 3450.), StairStyle::Straight)],
            vec![floor_of(6000., 3400.)],
        );
        let slab = &of(&d, SurfaceKind::Floor)[0];
        let flat = area_facing(slab, [0., 1., 0.]);
        assert!((flat - 2. * 5.1 * 3.4).abs() < 1e-3, "{flat}");
        assert!(met(slab, 2.5, 1.7).is_empty());
        assert!(met(slab, 1.0, 1.7).len() == 2 && met(slab, 4.0, 1.7).len() == 2);
        // four long sides now
        assert!((area_facing(slab, [1., 0., 0.]) - 4. * 3.4 * 0.32).abs() < 1e-3);
        // a cupboard the opening swallows whole is just open
        let d = stacked(
            vec![stairs((400., 3400.), StairStyle::Straight)],
            vec![floor_of(800., 1000.)],
        );
        assert!(of(&d, SurfaceKind::Floor).is_empty());
        assert_eq!(build(&d).skipped, 0);
    }

    #[test]
    fn up_to_the_ground_shows_the_stairs() {
        // a wall lower than the ceiling doesn't change the climb
        let mut d = stacked(
            vec![
                wall(0., 2300.),
                stairs((2500., 3700.), StairStyle::Straight),
            ],
            vec![],
        );
        for ground_ceiling in [Some(2500.), None] {
            d.ground_ceiling = ground_ceiling;
            let ground = loma_core::query::up_to(&d, None);
            let (whole, cut) = (
                of(&d, SurfaceKind::Stairs),
                of(&ground, SurfaceKind::Stairs),
            );
            assert_eq!(cut.len(), 1);
            assert_eq!(whole, cut, "{ground_ceiling:?}");
        }
    }

    /// The corners of each triangle, as whole tenths of a millimetre.
    fn corners(m: &MeshData) -> Vec<[[i64; 3]; 3]> {
        let at = |i: u32| m.positions[i as usize].map(|v| (f64::from(v) * 1e4).round() as i64);
        m.indices
            .chunks(3)
            .map(|t| [at(t[0]), at(t[1]), at(t[2])])
            .collect()
    }

    fn door(width: f64, at: f64, wall: ObjectId) -> ObjectKind {
        ObjectKind::Opening {
            on: loma_core::model::WallAnchor { wall, at },
            width,
            kind: OpeningKind::Door {
                style: DoorStyle::Single,
                height: 2100.,
                flip_hinge: false,
                flip_side: false,
            },
        }
    }

    fn window(at: f64, sill: f64, head: f64, wall: ObjectId) -> ObjectKind {
        ObjectKind::Opening {
            on: loma_core::model::WallAnchor { wall, at },
            width: 600.,
            kind: OpeningKind::Window { sill, head },
        }
    }

    #[test]
    fn a_wall_is_one_skin() {
        let mut d = Document::new("g", 0);
        let w = add(&mut d, piece((0., 0.), (6000., 0.), 200.));
        add(&mut d, door(800., 1000., w));
        add(&mut d, window(2500., 900., 2100., w));
        add(&mut d, window(4000., 1200., 2500., w)); // up to the top
        let m = walls(&d);
        let all = corners(&m);
        for (i, t) in all.iter().enumerate() {
            let mut a = *t;
            a.sort_unstable();
            for u in &all[..i] {
                let mut b = *u;
                b.sort_unstable();
                assert_ne!(a, b, "twice the same triangle");
            }
        }
        // across the wall: its ends, and the sides of the three holes
        let across = area_facing(&m, [1., 0., 0.]);
        let want = 2. * 0.2 * (2.5 + 2.1 + 1.2 + 1.3);
        assert!((across - want).abs() < 0.01, "{across} {want}");
        // no corner lies halfway along another triangle's edge: that leaves
        // pinholes where light comes through
        let points: std::collections::BTreeSet<_> = all.iter().flatten().collect();
        for t in &all {
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                let ab = [0, 1, 2].map(|i| (b[i] - a[i]) as f64);
                let len2: f64 = ab.iter().map(|v| v * v).sum();
                for p in &points {
                    let ap = [0, 1, 2].map(|i| (p[i] - a[i]) as f64);
                    let along = (0..3).map(|i| ap[i] * ab[i]).sum::<f64>() / len2;
                    let off: f64 = (0..3).map(|i| (ap[i] - along * ab[i]).powi(2)).sum();
                    assert!(
                        off.sqrt() > 2.0
                            || along * len2.sqrt() < 2.0
                            || (1. - along) * len2.sqrt() < 2.0,
                        "{p:?} on {a:?} to {b:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_hundred_windows_are_quick() {
        let mut d = Document::new("g", 0);
        let w = add(&mut d, piece((0., 0.), (100_000., 0.), 200.));
        let plain = area_facing(&walls(&d), SIDE);
        for i in 0..100 {
            let i = f64::from(i);
            add(
                &mut d,
                window(500. + 1000. * i, 500. + i, 1500. + 2. * i, w),
            );
        }
        let t = std::time::Instant::now();
        let m = walls(&d);
        assert!(t.elapsed().as_millis() < 500, "{:?}", t.elapsed());
        let holes: f64 = (0..100).map(|i| 0.6 * (1.0 + 0.001 * f64::from(i))).sum();
        assert!(near(area_facing(&m, SIDE), plain - 2. * holes));
    }

    fn room(x0: f64, y0: f64, x1: f64, y1: f64, floor: FloorFinish) -> ObjectKind {
        ObjectKind::Room {
            shape: Shape::rect(Point::new(x0, y0), x1 - x0, y1 - y0),
            holes: vec![],
            floor,
            height: 2500.,
            seed: None,
        }
    }

    /// A wall along x with a door in it, 3 to 3.8 m, and these rooms.
    fn doorway(rooms: Vec<ObjectKind>) -> Document {
        let mut d = Document::new("g", 0);
        let w = add(&mut d, piece((0., 0.), (6000., 0.), 200.));
        add(&mut d, door(800., 3400., w));
        rooms.into_iter().for_each(|r| {
            add(&mut d, r);
        });
        d
    }

    /// Floor (m²) of a kind inside the wall, and how high it is.
    fn in_wall(d: &Document, kind: SurfaceKind) -> (f64, f32) {
        let mut out = (0.0, 0.0);
        for mut m in of(d, kind) {
            let inside = |i: u32| m.positions[i as usize][2].abs() < 0.1001;
            let (ups, inside): (Vec<_>, Vec<_>) = (
                m.normals.iter().map(|n| n[1] > 0.9).collect(),
                (0..m.positions.len() as u32).map(inside).collect(),
            );
            let keep = |t: &&[u32]| t.iter().all(|i| ups[*i as usize] && inside[*i as usize]);
            m.indices = m
                .indices
                .chunks(3)
                .filter(keep)
                .flatten()
                .copied()
                .collect();
            if let Some(i) = m.indices.first() {
                out.1 = m.positions[*i as usize][1];
            }
            out.0 += area_facing(&m, [0., 1., 0.]);
        }
        out
    }

    #[test]
    fn a_doorway_has_the_rooms_floor() {
        use FloorFinish::{Tile, Wood};
        let d = doorway(vec![
            room(0., 100., 6000., 3000., Tile),
            room(0., -3000., 6000., -100., Wood),
        ]);
        for kind in [SurfaceKind::FloorTile, SurfaceKind::Floor] {
            let (area, top) = in_wall(&d, kind);
            assert!(near(area, 0.8 * 0.1), "{kind:?} {area}");
            assert!((top - crate::house::FLOOR_M as f32).abs() < 1e-5);
        }
    }

    #[test]
    fn an_outside_door_has_the_inside_floor() {
        let d = doorway(vec![room(0., 100., 6000., 3000., FloorFinish::Tile)]);
        assert!(near(in_wall(&d, SurfaceKind::FloorTile).0, 0.8 * 0.2));
        assert_eq!(in_wall(&d, SurfaceKind::FloorStone).0, 0.0);
    }

    #[test]
    fn a_door_without_rooms_has_a_step() {
        assert!(near(
            in_wall(&doorway(vec![]), SurfaceKind::FloorStone).0,
            0.8 * 0.2
        ));
    }

    #[test]
    fn a_doorway_upstairs_is_upstairs() {
        let mut d = stacked(vec![], vec![piece((0., 0.), (6000., 0.), 200.)]);
        let (w, storey) = (d.objects[0].id, d.objects[0].storey);
        for k in [
            door(800., 3400., w),
            room(0., 100., 6000., 3000., FloorFinish::Tile),
        ] {
            add(&mut d, k);
            d.objects.last_mut().unwrap().storey = storey;
        }
        let level = d.level(storey) / 1000.;
        let (area, top) = in_wall(&d, SurfaceKind::FloorTile);
        assert!(near(area, 0.16));
        assert!((f64::from(top) - level - crate::house::FLOOR_M).abs() < 1e-4);
        // a room on another floor doesn't count
        d.objects.last_mut().unwrap().storey = None;
        assert_eq!(in_wall(&d, SurfaceKind::FloorTile).0, 0.0);
    }

    #[test]
    fn a_window_down_to_the_floor_is_no_doorway() {
        let mut d = Document::new("g", 0);
        let w = add(&mut d, piece((0., 0.), (6000., 0.), 200.));
        add(&mut d, window(3000., 0., 2100., w));
        assert_eq!(in_wall(&d, SurfaceKind::FloorStone).0, 0.0);
    }
}
