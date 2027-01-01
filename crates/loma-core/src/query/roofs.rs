//! Roofs in a design: what each piece stands on and what it lies against.

use super::house::wall_lines_on;
use crate::geometry::{
    IN_LINE, LaidRoof, NoRoof, Point, RoofPiece, RoofPlan, Space, TOUCH, WallLine, in_ring,
    join_roofs, lay, outsides, roof_corners, roof_sides, wall_outlines,
};
use crate::model::{Document, Object, ObjectKind, StoreyId};

/// Every piece of roof, as the pieces meet, in drawing order. Whoever draws
/// uses [`shown_roofs`], so a visible piece isn't cut by a hidden one.
pub fn roofs(doc: &Document) -> Vec<RoofPlan> {
    roofs_where(doc, |_| true)
}

/// [`roofs`] without what is on hidden layers.
pub fn shown_roofs(doc: &Document) -> Vec<RoofPlan> {
    roofs_where(doc, |o| doc.layer(o.layer).is_some_and(|l| l.visible))
}

fn roofs_where(doc: &Document, keep: impl Fn(&Object) -> bool) -> Vec<RoofPlan> {
    let floors: Vec<Option<StoreyId>> = std::iter::once(None)
        .chain(doc.storeys.iter().map(|s| Some(s.id)))
        .collect();
    let mut walls: Vec<Option<Vec<(WallLine, f64)>>> = vec![None; floors.len() + 1];
    let mut pieces = Vec::new();
    for o in doc.objects.iter().filter(|o| keep(o)) {
        let ObjectKind::Roof {
            style,
            pitch,
            overhang,
            covering,
            ..
        } = o.kind
        else {
            continue;
        };
        let Some(side) = roof_sides(&o.kind) else {
            continue;
        };
        let at = floors.iter().position(|f| *f == o.storey).unwrap_or(0);
        for i in [at, at + 1] {
            walls[i].get_or_insert_with(|| {
                floors
                    .get(i)
                    .map(|f| wall_lines_on(doc, *f))
                    .unwrap_or_default()
            });
        }
        let (own, above) = (walls[at].as_ref(), walls[at + 1].as_ref());
        let tallest = own
            .into_iter()
            .flatten()
            .filter(|(w, _)| under(w, |i, p| side.off(i, p)))
            .map(|(_, height)| *height)
            .reduce(f64::max);
        let base = match tallest {
            Some(h) => doc.reach(o.storey, h).1,
            None => doc.level(o.storey) + doc.ceiling(o.storey),
        };
        let against = [0, 1, 2, 3].map(|i| {
            let (a, b) = side.ends(i);
            above.into_iter().flatten().any(|(w, _)| {
                let along = w.end - w.start;
                let len = along.hypot();
                if len < 1e-6
                    || (along / len).dot(side.out[i]).abs() > (1.0 - IN_LINE * IN_LINE).sqrt()
                {
                    return false;
                }
                let off = side.off(i, w.start);
                let t = |p: Point| (p - a).dot(b - a) / (b - a).hypot2();
                let (s, e) = (t(w.start), t(w.end));
                (off - w.thickness / 2.0).abs() <= w.thickness / 2.0 + TOUCH
                    && s.max(e).min(1.0) - s.min(e).max(0.0) >= 0.5
            })
        });
        pieces.push(RoofPiece {
            id: o.id,
            floor: o.storey,
            base,
            side,
            style,
            pitch,
            overhang,
            covering,
            against,
        });
    }
    join_roofs(&pieces)
}

/// How much of a wall must be under a roof for it to stand on it (mm), if the
/// wall is that long: others only end there.
const RESTS: f64 = 500.0;

/// Whether wall `w` runs under a rectangle; `off` is how far a point is out
/// from each of its sides.
fn under(w: &WallLine, off: impl Fn(usize, Point) -> f64) -> bool {
    let (mut from, mut to) = (0.0_f64, 1.0_f64);
    for i in 0..4 {
        let (a, b) = (off(i, w.start), off(i, w.end));
        if a > 0.0 && b > 0.0 {
            return false;
        }
        if a > 0.0 {
            from = from.max(a / (a - b));
        } else if b > 0.0 {
            to = to.min(a / (a - b));
        }
    }
    let len = w.start.distance(w.end);
    (to - from) * len >= RESTS.min(len / 2.0) && to > from
}

/// The outer edges of the houses on `floor`, as roofs are laid on them.
pub fn houses(doc: &Document, floor: Option<StoreyId>) -> Vec<Vec<Point>> {
    let lines: Vec<WallLine> = (wall_lines_on(doc, floor).into_iter())
        .map(|w| w.0)
        .collect();
    outsides(&wall_outlines(&lines))
}

/// The floors of a design and the houses on each, lowest first.
type Floors = Vec<(Option<StoreyId>, Vec<Vec<Point>>)>;

fn all_houses(doc: &Document) -> Floors {
    let floors = std::iter::once(None).chain(doc.storeys.iter().map(|s| Some(s.id)));
    floors.map(|f| (f, houses(doc, f))).collect()
}

fn lay_on(
    doc: &Document,
    all: &Floors,
    at: usize,
    ring: &[Point],
) -> Result<Vec<LaidRoof>, NoRoof> {
    let above: Vec<Vec<Point>> = (all[at + 1..].iter())
        .flat_map(|(_, rings)| rings.iter().cloned())
        .collect();
    let there: Vec<[Point; 4]> = (doc.objects.iter())
        .filter(|o| o.storey == all[at].0)
        .filter_map(|o| roof_corners(&o.kind))
        .collect();
    lay(ring, &above, &there)
}

/// Roofs for the house at `p` on `floor`: over all of it that has no floor
/// above and no roof yet.
pub fn lay_roof(
    doc: &Document,
    floor: Option<StoreyId>,
    p: Point,
) -> Result<Vec<LaidRoof>, NoRoof> {
    let all = all_houses(doc);
    let at = all
        .iter()
        .position(|f| f.0 == floor)
        .ok_or(NoRoof::Outside)?;
    let ring = all[at].1.iter().find(|r| in_ring(r, p));
    lay_on(doc, &all, at, ring.ok_or(NoRoof::Outside)?)
}

/// [`lay_roof`] on every floor of the house at `p`, lowest first.
pub fn lay_roofs(
    doc: &Document,
    floor: Option<StoreyId>,
    p: Point,
) -> Result<Vec<(Option<StoreyId>, LaidRoof)>, NoRoof> {
    /// Houses on two floors sharing this much (mm²) are one.
    const SHARED: f64 = 1_000_000.0;
    let all = all_houses(doc);
    let at = all
        .iter()
        .position(|f| f.0 == floor)
        .ok_or(NoRoof::Outside)?;
    let space = |r: &Vec<Point>| Space {
        outer: r.clone(),
        holes: Vec::new(),
    };
    let mut ours: Vec<Vec<bool>> = all.iter().map(|f| vec![false; f.1.len()]).collect();
    let here = all[at].1.iter().position(|r| in_ring(r, p));
    ours[at][here.ok_or(NoRoof::Outside)?] = true;
    // up from the one clicked, then down from the top
    let up = (at + 1..all.len()).map(|f| (f, f - 1));
    let down = (0..all.len() - 1).rev().map(|f| (f, f + 1));
    for (to, from) in up.chain(down) {
        for i in 0..all[to].1.len() {
            let mine = space(&all[to].1[i]);
            let meets = (all[from].1.iter().zip(&ours[from]))
                .any(|(r, ours)| *ours && mine.overlap(&space(r)) >= SHARED);
            ours[to][i] |= meets;
        }
    }
    let mut out = Vec::new();
    let mut why = Vec::new();
    for (f, (id, rings)) in all.iter().enumerate() {
        for (ring, _) in rings.iter().zip(&ours[f]).filter(|(_, ours)| **ours) {
            match lay_on(doc, &all, f, ring) {
                Ok(laid) => out.extend(laid.into_iter().map(|l| (*id, l))),
                Err(no) => why.push(no),
            }
        }
    }
    if !out.is_empty() {
        return Ok(out);
    }
    Err([NoRoof::NotSquare, NoRoof::Covered]
        .into_iter()
        .find(|no| why.contains(no))
        .unwrap_or(NoRoof::Outside))
}
