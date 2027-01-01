//! Roofs in 3D: what is seen of each slope with its covering on top, boards
//! under it and round its edges, and walls up to it at the open ends.

use kurbo::Vec2;
use loma_core::geometry::{High, Plane, Point, RoofPlan};
use loma_core::model::{Covering, Document, Object, ObjectKind};

use crate::furniture::PAINT;
use crate::parts::cross;
use crate::{MeshBuilder, MeshData, Rgba, SurfaceKind, house, own_color, surface_color};

/// How thick a roof is, straight up (mm). It lies on the plane of its plan.
const THICK: f64 = 200.0;
/// How thick the wall at an open end is (mm).
const GABLE: f64 = 100.0;
/// Corners this close to an edge (mm) are put on it, so no light comes
/// through between two parts.
const ON_EDGE: f64 = 0.05;
/// How far off a wall's middle line, beyond its face, a gable still is its
/// (mm).
const OVER: f64 = 30.0;

pub(crate) fn surface(c: Covering) -> SurfaceKind {
    match c {
        Covering::Tiles => SurfaceKind::RoofTiles,
        Covering::Slate => SurfaceKind::Slate,
        Covering::Metal => SurfaceKind::RoofMetal,
        Covering::Felt => SurfaceKind::Felt,
    }
}

/// A part of a slope, as it lies on the plan.
struct Part {
    roof: usize,
    plane: Plane,
    ring: Vec<Point>,
}

/// A surface of one kind and colour, for all the roofs together.
struct Surface {
    kind: SurfaceKind,
    color: Rgba,
    mesh: MeshBuilder,
    /// How the texture lies, as in `MeshData`; empty for what has none of its
    /// own.
    lay: Vec<([f32; 2], [f32; 4])>,
}

#[derive(Default)]
struct Made(Vec<Surface>);

impl Made {
    fn of(&mut self, kind: SurfaceKind, color: Rgba) -> &mut Surface {
        let same = |s: &Surface| s.kind == kind && s.color == color;
        let i = self.0.iter().position(same).unwrap_or_else(|| {
            self.0.push(Surface {
                kind,
                color,
                mesh: MeshBuilder::default(),
                lay: vec![],
            });
            self.0.len() - 1
        });
        &mut self.0[i]
    }
}

fn metres(p: Point, up: f64) -> [f64; 3] {
    [p.x / 1000.0, up / 1000.0, p.y / 1000.0]
}

/// Every roof that is shown, as meshes: one for each covering, colour of
/// wall, and the boards.
pub(crate) fn roofs(doc: &Document, plans: &[RoofPlan]) -> Vec<MeshData> {
    let mut parts: Vec<Part> = vec![];
    for (roof, plan) in plans.iter().enumerate() {
        for f in &plan.faces {
            parts.extend(f.seen.iter().map(|ring| Part {
                roof,
                plane: f.plane,
                ring: ring.clone(),
            }));
        }
    }
    meet_corner_to_corner(&mut parts);

    let objects: std::collections::HashMap<_, _> = doc.objects.iter().map(|o| (o.id, o)).collect();
    let mut made = Made::default();
    for part in &parts {
        let plan = &plans[part.roof];
        let Some(o) = objects.get(&plan.id) else {
            continue;
        };
        let kind = surface(plan.covering);
        add_top(&mut made, kind, surface_color(o, kind), part, &plan.eaves);
        let boards = made.of(SurfaceKind::Painted, PAINT);
        add_boards(&mut boards.mesh, part, &plan.eaves);
    }
    for plan in plans {
        for gable in &plan.gables {
            let color = (wall_under(doc, plan, gable).cloned())
                .map_or(crate::rgba(house::WALL_COLOR), |w| {
                    own_color(&w, house::WALL_COLOR)
                });
            add_gable(
                &mut made.of(SurfaceKind::HouseWall, color).mesh,
                plan,
                gable,
            );
        }
    }
    (made.0.into_iter())
        .filter(|s| !s.mesh.is_empty())
        .map(|s| MeshData {
            lay: s.lay,
            ..s.mesh.finish(s.kind, s.color)
        })
        .collect()
}

/// Put every corner that lies on another part's edge into that edge.
fn meet_corner_to_corner(parts: &mut [Part]) {
    let mut corners: Vec<High> = (parts.iter())
        .flat_map(|p| {
            p.ring.iter().map(|q| High {
                at: *q,
                up: p.plane.at(*q),
            })
        })
        .collect();
    corners.sort_by(|a, b| a.at.x.total_cmp(&b.at.x));
    for part in parts {
        let mut ring = Vec::with_capacity(part.ring.len());
        for (i, a) in part.ring.iter().enumerate() {
            let b = part.ring[(i + 1) % part.ring.len()];
            ring.push(*a);
            let along = b - *a;
            let len = along.hypot();
            if len < ON_EDGE {
                continue;
            }
            let (lo, hi) = (a.x.min(b.x) - ON_EDGE, a.x.max(b.x) + ON_EDGE);
            let (low, high) = (a.y.min(b.y) - ON_EDGE, a.y.max(b.y) + ON_EDGE);
            let first = corners.partition_point(|c| c.at.x < lo);
            let mut on: Vec<(f64, Point)> = (corners[first..].iter())
                .take_while(|c| c.at.x <= hi)
                .filter(|c| c.at.y >= low && c.at.y <= high)
                .filter(|c| (along.cross(c.at - *a) / len).abs() <= ON_EDGE)
                .filter(|c| (part.plane.at(c.at) - c.up).abs() <= ON_EDGE * 4.0)
                .map(|c| (along.dot(c.at - *a) / len, c.at))
                .filter(|(t, _)| *t > ON_EDGE && *t < len - ON_EDGE)
                .collect();
            on.sort_by(|x, y| x.0.total_cmp(&y.0));
            on.dedup_by(|x, y| (x.0 - y.0).abs() <= ON_EDGE);
            ring.extend(on.into_iter().map(|(_, p)| p));
        }
        part.ring = ring;
    }
}

/// Triangles filling a convex ring that may have corners along its sides:
/// from its middle, so none is without area.
fn fan(ring: &[Point]) -> impl Iterator<Item = [Point; 3]> + '_ {
    let n = ring.len();
    let sum = ring.iter().fold(Vec2::ZERO, |s, p| s + p.to_vec2());
    let middle = (sum / n.max(1) as f64).to_point();
    (0..n).map(move |i| [middle, ring[i], ring[(i + 1) % n]])
}

/// The covering: rows lie level and seams run down the slope.
fn add_top(made: &mut Made, kind: SurfaceKind, color: Rgba, part: &Part, eaves: &[Point]) {
    let rise = part.plane.rise;
    let steep = (1.0 + rise.hypot2()).sqrt();
    let normal = [-rise.x / steep, 1.0 / steep, -rise.y / steep];
    // up the slope on the plan; a flat roof runs as its sides do
    let uphill = if rise.hypot() > 1e-9 {
        rise / rise.hypot()
    } else {
        let side = eaves[1] - eaves[0];
        Vec2::new(-side.y, side.x) / side.hypot().max(1e-9)
    };
    let up = [uphill.x, uphill.dot(rise), uphill.y].map(|v| v / steep);
    let along = cross(up, normal);
    let Surface { mesh: b, lay, .. } = made.of(kind, color);
    for t in fan(&part.ring) {
        let [p, q, r] = t.map(|p| metres(p, part.plane.at(p) + THICK));
        let before = b.positions.len();
        b.triangle(p, q, r, normal);
        lay.extend(b.positions[before..].iter().map(|p| {
            let p = p.map(f64::from);
            let flat = Point::new(p[0], p[2]);
            let level = Vec2::new(along[0], along[2]);
            let on = [
                flat.to_vec2().dot(level) as f32,
                (-flat.to_vec2().dot(uphill) * steep) as f32,
            ];
            (on, [along[0] as f32, along[1] as f32, along[2] as f32, 1.0])
        }));
    }
}

/// The underside, and a board wherever the slope ends at the piece's edge.
fn add_boards(b: &mut MeshBuilder, part: &Part, eaves: &[Point]) {
    let rise = part.plane.rise;
    let steep = (1.0 + rise.hypot2()).sqrt();
    let down = [rise.x / steep, -1.0 / steep, rise.y / steep];
    for t in fan(&part.ring) {
        let [p, q, r] = t.map(|p| metres(p, part.plane.at(p)));
        b.triangle(p, q, r, down);
    }
    let n = part.ring.len();
    for i in 0..n {
        let (p, q) = (part.ring[i], part.ring[(i + 1) % n]);
        if p.distance(q) < 0.1 {
            continue;
        }
        let edge = (0..eaves.len()).find_map(|k| {
            let (s, e) = (eaves[k], eaves[(k + 1) % eaves.len()]);
            let way = (e - s) / (e - s).hypot().max(1e-9);
            let on = |p: Point| way.cross(p - s).abs() < ON_EDGE;
            (on(p) && on(q)).then_some(Vec2::new(way.y, -way.x))
        });
        if let Some(out) = edge {
            let at = |p: Point, more: f64| metres(p, part.plane.at(p) + more);
            let out = [out.x, 0.0, out.y];
            b.quad(at(p, 0.0), at(q, 0.0), at(q, THICK), at(p, THICK), out);
        }
    }
}

/// The wall at an open end: its outer face, and an inner one a little way in.
fn add_gable(b: &mut MeshBuilder, plan: &RoofPlan, gable: &[High]) {
    let middle =
        plan.eaves.iter().fold(Vec2::ZERO, |s, p| s + p.to_vec2()) / plan.eaves.len().max(1) as f64;
    // its longest way along the plan
    let far = (gable.iter())
        .map(|h| h.at - gable[0].at)
        .fold(
            Vec2::ZERO,
            |a, v| if v.hypot2() > a.hypot2() { v } else { a },
        );
    if gable.len() < 3 || far.hypot() < 1e-6 {
        return;
    }
    let side = Vec2::new(-far.y, far.x) / far.hypot();
    let inward = if side.dot(middle - gable[0].at.to_vec2()) < 0.0 {
        -side
    } else {
        side
    };
    let outer: Vec<[f64; 3]> = gable.iter().map(|h| metres(h.at, h.up)).collect();
    let inner: Vec<[f64; 3]> = (gable.iter())
        .map(|h| {
            let at = h.at + inward * GABLE;
            // under the slope there too
            let up = plan.up_at(at).map_or(h.up, |up| h.up.min(up));
            metres(at, up.max(plan.base.min(h.up)))
        })
        .collect();
    let face = [inward.x, 0.0, inward.y];
    for k in 1..gable.len() - 1 {
        b.triangle(outer[0], outer[k], outer[k + 1], face.map(|v| -v));
        b.triangle(inner[0], inner[k], inner[k + 1], face);
    }
}

/// The wall a gable stands on.
fn wall_under<'a>(doc: &'a Document, plan: &RoofPlan, gable: &[High]) -> Option<&'a Object> {
    let low: Vec<Point> = (gable.iter())
        .filter(|h| h.up <= plan.base + 1.0)
        .map(|h| h.at)
        .collect();
    let (a, b) = (*low.first()?, *low.last()?);
    let places: Vec<Point> = (1..10).map(|i| a.lerp(b, f64::from(i) / 10.0)).collect();
    let on = |o: &Object| -> usize {
        let ObjectKind::Wall {
            start,
            end,
            thickness,
            ..
        } = &o.kind
        else {
            return 0;
        };
        let along = *end - *start;
        let len2 = along.hypot2().max(1e-9);
        let near = |p: &&Point| {
            let t = ((**p - *start).dot(along) / len2).clamp(0.0, 1.0);
            p.distance(*start + along * t) <= thickness / 2.0 + OVER
        };
        places.iter().filter(near).count()
    };
    (doc.objects.iter())
        .filter(|o| o.storey == plan.floor && doc.layer(o.layer).is_some_and(|l| l.visible))
        .map(|o| (on(o), o))
        .filter(|(n, _)| *n > 0)
        .reduce(|best, o| if o.0 > best.0 { o } else { best })
        .map(|(_, o)| o)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parts::{dot, flicker, minus};
    use crate::test_util::doc_with;
    use crate::{Scene, build, rgba};
    use loma_core::model::{Color, RoofStyle, Storey, StoreyId};
    use loma_core::query::{shown_roofs, up_to};

    const STYLES: [RoofStyle; 4] = [
        RoofStyle::Gable,
        RoofStyle::Hip,
        RoofStyle::Slope,
        RoofStyle::Flat,
    ];

    fn roof(
        x: f64,
        y: f64,
        length: f64,
        width: f64,
        rotation: f64,
        style: RoofStyle,
    ) -> ObjectKind {
        ObjectKind::Roof {
            center: Point::new(x, y),
            length,
            width,
            rotation,
            style,
            pitch: 35.,
            overhang: 300.,
            covering: Covering::Tiles,
        }
    }

    fn with(mut kind: ObjectKind, to: Covering) -> ObjectKind {
        if let ObjectKind::Roof { covering, .. } = &mut kind {
            *covering = to;
        }
        kind
    }

    fn wall(a: (f64, f64), b: (f64, f64)) -> ObjectKind {
        ObjectKind::Wall {
            start: a.into(),
            end: b.into(),
            thickness: 300.,
            height: 2500.,
        }
    }

    /// Walls round 10.3 × 7.3 m (their outer faces), middle at 0, 0.
    fn walls() -> Vec<ObjectKind> {
        let (x, y) = (5000., 3500.);
        let c = [(-x, -y), (x, -y), (x, y), (-x, y)];
        (0..4).map(|i| wall(c[i], c[(i + 1) % 4])).collect()
    }

    /// An L: a main roof and a wing running into its front.
    fn l_shape(style: RoofStyle) -> Vec<ObjectKind> {
        vec![
            roof(0., 0., 10_300., 7_300., 0., style),
            roof(-3000., 5650., 4000., 4300., 90., style),
        ]
    }

    fn is_roof(k: SurfaceKind) -> bool {
        use SurfaceKind::*;
        matches!(k, RoofTiles | Slate | RoofMetal | Felt)
    }

    /// The highest face straight above or below `p`: how high, and of what.
    fn first_from_above(s: &Scene, p: Point) -> Option<(f64, SurfaceKind)> {
        let (x, z) = (p.x / 1000., p.y / 1000.);
        let mut best: Option<(f64, SurfaceKind)> = None;
        for m in s.meshes.iter().filter(|m| m.kind != SurfaceKind::Ground) {
            for t in m.indices.chunks(3) {
                let [a, b, c] = [0, 1, 2].map(|i| m.positions[t[i] as usize].map(f64::from));
                let of = |p: [f64; 3], q: [f64; 3]| {
                    (q[0] - p[0]) * (z - p[2]) - (q[2] - p[2]) * (x - p[0])
                };
                let (u, v, w) = (of(b, c), of(c, a), of(a, b));
                let all = u + v + w;
                if all.abs() < 1e-9 || [u, v, w].iter().any(|k| k / all < -1e-6) {
                    continue;
                }
                let y = (u * a[1] + v * b[1] + w * c[1]) / all;
                if best.is_none_or(|b| y > b.0) {
                    best = Some((y, m.kind));
                }
            }
        }
        best
    }

    #[test]
    fn closed_from_above() {
        for style in STYLES {
            let d = doc_with([walls(), l_shape(style)].concat());
            let s = build(&d);
            let plans = shown_roofs(&d);
            let mut looked = 0;
            for i in 0..110 {
                for j in 0..119 {
                    // (not along the edges themselves)
                    let p = Point::new(-5447.3 + 99.1 * i as f64, -3946.7 + 99.7 * j as f64);
                    let ups = plans.iter().filter_map(|r| r.up_at(p));
                    let Some(up) = ups.reduce(f64::max) else {
                        continue;
                    };
                    looked += 1;
                    let (y, kind) = first_from_above(&s, p).expect("a roof over it");
                    assert!(is_roof(kind), "{style:?} {p:?} {kind:?}");
                    assert!(
                        (y * 1000. - up - THICK).abs() < 1.,
                        "{style:?} {p:?} {y} {up}"
                    );
                }
            }
            assert!(looked > 9000, "{looked}");
        }
    }

    #[test]
    fn faces_look_outwards() {
        for style in STYLES {
            let s = build(&doc_with(vec![roof(0., 0., 8000., 6000., 30., style)]));
            let mut sides = 0;
            for m in s.meshes.iter().filter(|m| m.kind != SurfaceKind::Ground) {
                for t in m.indices.chunks(3) {
                    let [a, b, c] = [0, 1, 2].map(|i| m.positions[t[i] as usize].map(f64::from));
                    let n = m.normals[t[0] as usize].map(f64::from);
                    assert!(
                        dot(cross(minus(b, a), minus(c, a)), n) > 0.,
                        "{style:?} {a:?}"
                    );
                    assert!(!is_roof(m.kind) || n[1] > 0.5);
                    if m.kind == SurfaceKind::Painted && n[1] == 0. {
                        sides += 1;
                        assert!(n[0] * a[0] + n[2] * a[2] > 0., "{style:?} {a:?} {n:?}");
                    }
                }
            }
            assert!(sides >= 8, "{style:?}: a board round all of it");
        }
    }

    #[test]
    fn no_light_between_the_parts() {
        // every edge of the covering is shared by two triangles, or ends at a board
        for style in STYLES {
            let s = build(&doc_with(l_shape(style)));
            let m = s.meshes.iter().find(|m| is_roof(m.kind)).unwrap();
            let key = |i: u32| m.positions[i as usize].map(|v| (v * 5000.).round() as i64);
            let mut edges = std::collections::HashMap::<_, i32>::new();
            for t in m.indices.chunks(3) {
                for k in 0..3 {
                    let (a, b) = (key(t[k]), key(t[(k + 1) % 3]));
                    *edges.entry((a.min(b), a.max(b))).or_default() += if a < b { 1 } else { -1 };
                }
            }
            let plans = shown_roofs(&doc_with(l_shape(style)));
            for ((a, b), n) in edges.iter().filter(|(_, n)| **n != 0) {
                let middle = Point::new((a[0] + b[0]) as f64 / 10., (a[2] + b[2]) as f64 / 10.);
                let at_an_edge = plans.iter().any(|r| {
                    (0..4).any(|i| {
                        let (s, e) = (r.eaves[i], r.eaves[(i + 1) % 4]);
                        ((e - s).cross(middle - s) / (e - s).hypot()).abs() < 1.
                    })
                });
                assert!(at_an_edge, "{style:?}: {a:?} {b:?} {n}");
            }
        }
    }

    #[test]
    fn nothing_flickers() {
        let one = |x, y, style| roof(x, y, 8000., 6000., 0., style);
        for style in STYLES {
            let designs = [
                [walls(), l_shape(style)].concat(),
                // two alike but for their covering, and one half over another
                vec![
                    one(0., 0., style),
                    with(one(0., 0., style), Covering::Metal),
                ],
                vec![
                    one(0., 0., style),
                    with(one(3000., 0., style), Covering::Slate),
                ],
                vec![
                    one(0., 0., style),
                    with(one(3000., 1000., style), Covering::Felt),
                ],
                // one small inside a large one, and side by side
                vec![
                    one(0., 0., style),
                    with(roof(500., 300., 2000., 1500., 0., style), Covering::Felt),
                ],
                vec![
                    one(0., 0., style),
                    with(one(8000., 0., style), Covering::Slate),
                ],
            ];
            for (i, kinds) in designs.into_iter().enumerate() {
                let s = build(&doc_with(kinds));
                // (the ground, first, has many faces and nothing near it)
                assert_eq!(flicker(&s.meshes[1..]), None, "{style:?} {i}");
            }
        }
    }

    #[test]
    fn gables_meet_the_walls() {
        let mut d = doc_with(
            [
                walls(),
                vec![roof(0., 0., 10_300., 7_300., 0., RoofStyle::Gable)],
            ]
            .concat(),
        );
        // the wall under the left end is red
        let red = Color(200, 30, 30, 255);
        d.objects[3].style.fill = Some(red);
        let s = build(&d);
        let end = |x: f32| {
            let on = |m: &MeshData, t: &[u32]| {
                t.iter()
                    .all(|i| (m.positions[*i as usize][0] - x).abs() < 1e-4)
            };
            let mut low = f32::MAX;
            let mut high = 0f32;
            let mut color = None;
            for m in s.meshes.iter().filter(|m| m.kind == SurfaceKind::HouseWall) {
                for t in m.indices.chunks(3).filter(|t| on(m, t)) {
                    let ys = t.iter().map(|i| m.positions[*i as usize][1]);
                    let (lo, hi) = ys.fold((f32::MAX, 0f32), |(a, b), y| (a.min(y), b.max(y)));
                    if hi > 2.6 {
                        (low, high, color) = (low.min(lo), high.max(hi), Some(m.color));
                    }
                }
            }
            (low, high, color)
        };
        let tip = (2500. + 3650. * 35f64.to_radians().tan()) as f32 / 1000.;
        for (x, want) in [(-5.15, rgba(red)), (5.15, rgba(house::WALL_COLOR))] {
            let (low, high, color) = end(x);
            assert!(
                (low - 2.5).abs() < 1e-4 && (high - tip).abs() < 1e-3,
                "{x}: {low} {high}"
            );
            assert_eq!(color, Some(want), "{x}");
        }
    }

    #[test]
    fn rows_run_level() {
        for style in STYLES {
            let s = build(&doc_with(vec![roof(700., 300., 8000., 6000., 25., style)]));
            for m in s.meshes.iter().filter(|m| is_roof(m.kind)) {
                assert_eq!(m.lay.len(), m.positions.len());
                for t in m.indices.chunks(3) {
                    let at = |k: usize| m.positions[t[k] as usize].map(f64::from);
                    let on = |k: usize| m.lay[t[k] as usize].0.map(f64::from);
                    let (_, [_, ty, _, _]) = m.lay[t[0] as usize];
                    assert!(ty.abs() < 1e-5);
                    for k in 1..3 {
                        let (v, w) = (
                            minus(at(k), at(0)),
                            [on(k)[0] - on(0)[0], on(k)[1] - on(0)[1]],
                        );
                        // as long on the texture as on the roof
                        assert!((w[0].hypot(w[1]) - dot(v, v).sqrt()).abs() < 1e-3);
                        if style != RoofStyle::Flat {
                            assert!((w[1] + v[1] / 35f64.to_radians().sin()).abs() < 1e-3);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn own_colour_wins() {
        let mut d = doc_with(vec![roof(0., 0., 8000., 6000., 0., RoofStyle::Hip)]);
        let top = |d: &Document| {
            let s = build(d);
            s.meshes.iter().find(|m| is_roof(m.kind)).unwrap().color
        };
        assert_eq!(Some(top(&d)), crate::natural_color(SurfaceKind::RoofTiles));
        let blue = Color(30, 60, 200, 255);
        d.objects[0].style.fill = Some(blue);
        assert_eq!(top(&d), rgba(blue));
    }

    #[test]
    fn looking_in() {
        let mut d = doc_with(vec![
            roof(0., 0., 8000., 6000., 0., RoofStyle::Gable),
            with(
                roof(0., 4500., 8000., 3000., 0., RoofStyle::Slope),
                Covering::Slate,
            ),
        ]);
        let id = StoreyId::new();
        d.ground_ceiling = Some(2500.);
        d.storeys = vec![Storey {
            id,
            name: String::new(),
            ceiling: 2500.,
        }];
        d.objects[0].storey = Some(id);
        let kinds = |d: &Document| {
            let mut k: Vec<_> = (build(d).meshes.iter().map(|m| m.kind))
                .filter(|k| is_roof(*k))
                .collect();
            k.sort_by_key(|k| format!("{k:?}"));
            k
        };
        assert_eq!(kinds(&d), [SurfaceKind::RoofTiles, SurfaceKind::Slate]);
        assert_eq!(kinds(&up_to(&d, Some(id))), [SurfaceKind::Slate]);
        assert_eq!(kinds(&up_to(&d, None)), []);
    }

    #[test]
    fn a_hidden_roof_is_not_there() {
        let mut d = doc_with(vec![roof(0., 0., 8000., 6000., 0., RoofStyle::Gable)]);
        d.layers[0].visible = false;
        assert_eq!(build(&d).meshes.len(), 1, "only the ground");
    }

    #[test]
    fn a_roof_changes_nothing_else() {
        let bare = build(&doc_with(walls()));
        let inside = roof(0., 0., 9000., 6000., 0., RoofStyle::Flat);
        let roofed = build(&doc_with([walls(), vec![inside]].concat()));
        let n = bare.meshes.len();
        assert_eq!(bare.meshes[1..], roofed.meshes[1..n]);
        assert!(roofed.meshes.len() > n);
        assert!(!bare.meshes.iter().any(|m| is_roof(m.kind)));
    }

    #[test]
    fn the_camera_frames_the_ridge() {
        let camera = |kinds| build(&doc_with(kinds)).camera.unwrap();
        let tower = vec![roof(0., 0., 5000., 5000., 0., RoofStyle::Hip)];
        let c = camera(tower.clone());
        let top = shown_roofs(&doc_with(tower))[0].top / 1000.;
        assert!((f64::from(c.target[1]) - top / 2.).abs() < 0.01);
        assert!(f64::from(c.radius) >= 1.2 * 5.6 * 2f64.sqrt());
        assert_eq!(camera(walls()).target[1], 0.);
    }

    #[test]
    fn odd_pieces() {
        let mut many = vec![];
        for i in 0..2000 {
            let k = f64::from(i);
            let spread = if i % 2 == 0 { 3000. } else { 200_000. };
            let at = |n: f64| ((k * n).fract() - 0.5) * spread;
            let size = |n: f64| 500. + (k * n).fract() * if i % 50 == 0 { 49_500. } else { 4000. };
            many.push(ObjectKind::Roof {
                center: Point::new(at(0.618_034), at(0.754_878)),
                length: size(0.569_840),
                width: size(0.381_966),
                rotation: (k * 37.) % 360.,
                style: STYLES[i as usize % 4],
                pitch: [5., 35., 60.][i as usize % 3],
                overhang: [0., 300., 1000.][i as usize % 3],
                covering: [Covering::Tiles, Covering::Slate, Covering::Metal][i as usize % 3],
            });
        }
        let d = doc_with(many);
        let plans = shown_roofs(&d);
        let start = std::time::Instant::now();
        let made = roofs(&d, &plans);
        let took = start.elapsed();
        println!("2000 pieces: {took:?}");
        let limit = if cfg!(debug_assertions) { 20_000 } else { 1000 };
        assert!(took.as_millis() < limit, "{took:?}");
        assert!(made.iter().all(|m| {
            let all = m.positions.iter().chain(&m.normals).flatten();
            all.chain(m.lay.iter().flat_map(|l| &l.0))
                .all(|v| v.is_finite())
        }));
    }
}
