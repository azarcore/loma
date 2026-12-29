//! Names on the plan: which things are named, and where the text goes.

use std::collections::HashMap;
use std::fmt::Write as _;

use kurbo::Rect;
use loma_core::geometry::{Point, Shape};
use loma_core::model::{Document, Object, ObjectId, ObjectKind, PlantCategory};
use loma_core::query::dimension_line;
use loma_core::units::{format_area, format_length};

use crate::house_plan::{centroid, room_texts};
use crate::part::Part;
use crate::plant_key::KeyRow;

/// Text size on screen (px).
pub const LABEL_PX: f64 = 11.0;
/// Text size on paper (mm): 6 point.
const PAPER_MM: f64 = 2.1;
/// How wide a picture of the plan is (px).
pub const PICTURE_PX: f64 = 1400.0;
const LINE_PX: f64 = 14.0;
/// Average width of a letter, as a part of the text size.
const LETTER: f64 = 0.56;
/// Plants of one kind this close (mm, edge to edge) share a name.
const NEIGHBOUR_MM: f64 = 600.0;
/// Size (px) of labels and dimensions that have none of their own.
const DEFAULT_TEXT_PX: f64 = 12.0;

/// One name on the plan.
#[derive(Clone, Debug, PartialEq)]
pub struct PlanLabel {
    /// What it names: one group of plants, or one object.
    pub ids: Vec<ObjectId>,
    /// Centre of the text block, world mm.
    pub at: Point,
    pub lines: Vec<String>,
}

pub(crate) fn text_width(text: &str, size: f64) -> f64 {
    text.chars().count() as f64 * LETTER * size
}

/// Width and height (world mm) of a label with these lines.
fn block(lines: &[String], mm_per_px: f64) -> (f64, f64) {
    let w = lines
        .iter()
        .map(|t| text_width(t, LABEL_PX))
        .fold(0.0, f64::max);
    (
        (w + 6.0) * mm_per_px,
        lines.len() as f64 * LINE_PX * mm_per_px,
    )
}

fn touch(a: Rect, b: Rect) -> bool {
    a.x0 < b.x1 && b.x0 < a.x1 && a.y0 < b.y1 && b.y0 < a.y1
}

/// `at`, moved so that a box of `size` around it lies inside `frame`; in the
/// middle of a frame that is too small for it.
fn inside(frame: Rect, at: Point, size: (f64, f64)) -> Point {
    let fit = |v: f64, from: f64, to: f64, half: f64| {
        if to - from < 2.0 * half {
            (from + to) / 2.0
        } else {
            v.clamp(from + half, to - half)
        }
    };
    Point::new(
        fit(at.x, frame.x0, frame.x1, size.0 / 2.0),
        fit(at.y, frame.y0, frame.y1, size.1 / 2.0),
    )
}

/// How far `p` is from `r` (0 inside).
fn distance(r: Rect, p: Point) -> f64 {
    p.distance(Point::new(p.x.clamp(r.x0, r.x1), p.y.clamp(r.y0, r.y1)))
}

/// An area's outline as straight pieces.
struct Outline {
    pts: Vec<Point>,
    bounds: Rect,
}

impl Outline {
    fn new(shape: &Shape) -> Self {
        Self {
            pts: shape.flatten(10.0),
            bounds: shape.bounding_box(),
        }
    }

    /// The stretches of the line at height `y` that lie inside.
    fn chords(&self, y: f64) -> Vec<(f64, f64)> {
        let n = self.pts.len();
        let mut xs: Vec<f64> = (0..n)
            .filter_map(|i| {
                let (p, q) = (self.pts[i], self.pts[(i + 1) % n]);
                ((p.y > y) != (q.y > y)).then(|| p.x + (y - p.y) / (q.y - p.y) * (q.x - p.x))
            })
            .collect();
        xs.sort_by(f64::total_cmp);
        xs.as_chunks::<2>().0.iter().map(|c| (c[0], c[1])).collect()
    }

    fn contains(&self, p: Point) -> bool {
        self.chords(p.y).iter().any(|c| c.0 <= p.x && p.x <= c.1)
    }

    /// True when all of `r` is inside.
    fn holds(&self, r: Rect) -> bool {
        [r.y0, r.center().y, r.y1]
            .into_iter()
            .all(|y| self.chords(y).iter().any(|c| c.0 <= r.x0 && r.x1 <= c.1))
    }

    /// True when some of it lies over `r`.
    fn covers(&self, r: Rect) -> bool {
        touch(self.bounds, r)
            && (self.pts.iter().any(|p| r.contains(*p))
                || [r.x0, r.center().x, r.x1].into_iter().any(|x| {
                    [r.y0, r.center().y, r.y1]
                        .into_iter()
                        .any(|y| self.contains(Point::new(x, y)))
                }))
    }

    /// Points inside where a name could go, the middle first.
    fn spots(&self) -> Vec<Point> {
        let b = self.bounds;
        let middle = centroid(&self.pts).unwrap_or(b.center());
        let mut spots: Vec<Point> = (1..24)
            .flat_map(|i| {
                let y = b.y0 + b.height() * f64::from(i) / 24.0;
                self.chords(y).into_iter().flat_map(move |(x0, x1)| {
                    (1..12).map(move |j| Point::new(x0 + (x1 - x0) * f64::from(j) / 12.0, y))
                })
            })
            .collect();
        spots.sort_by(|p, q| p.distance(middle).total_cmp(&q.distance(middle)));
        if self.contains(middle) {
            spots.insert(0, middle);
        }
        spots
    }
}

/// A name that could be shown.
struct Candidate {
    label: PlanLabel,
    selected: bool,
    /// How much ground it covers (mm²): bigger things are named first.
    ground: f64,
}

struct Plant {
    id: ObjectId,
    at: Point,
    r: f64,
}

/// Plants that stand together: chains of neighbours no more than
/// [`NEIGHBOUR_MM`] apart, edge to edge.
fn groups(plants: &[Plant]) -> Vec<Vec<usize>> {
    let widest = plants.iter().map(|p| p.r).fold(0.0, f64::max);
    let cell = 2.0 * widest + NEIGHBOUR_MM;
    let key = |p: Point| ((p.x / cell).floor() as i64, (p.y / cell).floor() as i64);
    let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (i, p) in plants.iter().enumerate() {
        grid.entry(key(p.at)).or_default().push(i);
    }
    let mut seen = vec![false; plants.len()];
    let mut out = Vec::new();
    for first in 0..plants.len() {
        if std::mem::replace(&mut seen[first], true) {
            continue;
        }
        let mut group = vec![first];
        let mut next = 0;
        while next < group.len() {
            let p = &plants[group[next]];
            next += 1;
            let (cx, cy) = key(p.at);
            for x in -1..=1 {
                for y in -1..=1 {
                    let near = (cx.saturating_add(x), cy.saturating_add(y));
                    for &j in grid.get(&near).into_iter().flatten() {
                        let q = &plants[j];
                        if !seen[j] && p.at.distance(q.at) - p.r - q.r <= NEIGHBOUR_MM {
                            seen[j] = true;
                            group.push(j);
                        }
                    }
                }
            }
        }
        out.push(group);
    }
    out
}

impl Plant {
    fn of(o: &Object) -> Option<Plant> {
        match &o.kind {
            ObjectKind::Plant {
                position, spread, ..
            } if position.is_finite() && spread.is_finite() => Some(Plant {
                id: o.id,
                at: *position,
                r: spread.max(0.0) / 2.0,
            }),
            _ => None,
        }
    }
}

/// "Lavender × 5", or only the name for one plant.
fn counted(name: &str, plants: usize) -> String {
    if plants > 1 {
        format!("{name} × {plants}")
    } else {
        name.to_string()
    }
}

fn bounds_of(plants: &[Plant], group: &[usize]) -> Rect {
    group
        .iter()
        .map(|&i| {
            let p = &plants[i];
            Rect::from_center_size(p.at, (2.0 * p.r, 2.0 * p.r))
        })
        .reduce(|a, b| a.union(b))
        .unwrap_or_default()
}

fn plant_label(
    name: &str,
    plants: &[Plant],
    group: &[usize],
    mm_per_px: f64,
    keep_clear: &[Rect],
) -> PlanLabel {
    let lines = vec![counted(name, group.len())];
    let (w, h) = block(&lines, mm_per_px);
    let bounds = bounds_of(plants, group);
    let on_crown = match group {
        [one] if plants[*one].r * 2.0 > w => Some(plants[*one].at),
        _ => None,
    };
    let under = Point::new(bounds.center().x, bounds.y1 + h / 2.0);
    let above = Point::new(under.x, bounds.y0 - h / 2.0);
    let clear = |at: &Point| {
        let r = Rect::from_center_size(*at, (w, h));
        !keep_clear.iter().any(|k| touch(*k, r))
    };
    // the first place no mark is in; if there is none, where it belongs
    let at = on_crown
        .into_iter()
        .chain([under, above])
        .find(clear)
        .unwrap_or(on_crown.unwrap_or(under));
    PlanLabel {
        ids: group.iter().map(|&i| plants[i].id).collect(),
        at,
        lines,
    }
}

/// The boxes of texts that are always on the plan (room names, labels,
/// dimensions), and the outlines of areas, structures and rooms.
fn on_plan(
    doc: &Document,
    wells: &[Vec<Point>],
    visible: &[&Object],
    mm_per_px: f64,
) -> (Vec<Rect>, Vec<(usize, Outline)>) {
    let mut taken: Vec<Rect> = Vec::new();
    let mut surfaces: Vec<(usize, Outline)> = Vec::new();
    let text_box = |at: Point, text: &str, size: f64| {
        Rect::from_center_size(at, (text_width(text, size), size * 1.3))
    };
    let default_size = DEFAULT_TEXT_PX * mm_per_px;
    for (i, o) in visible.iter().enumerate() {
        match &o.kind {
            ObjectKind::Area { shape, .. }
            | ObjectKind::Structure {
                footprint: shape, ..
            } => surfaces.push((i, Outline::new(shape))),
            ObjectKind::Room { shape, .. } => {
                surfaces.push((i, Outline::new(shape)));
                for (at, text, size) in room_texts(doc, &o.name, &o.kind, wells) {
                    taken.push(text_box(at, &text, size));
                }
            }
            ObjectKind::Label {
                position,
                text,
                size,
            } => {
                let size = if *size > 0.0 { *size } else { default_size };
                taken.push(text_box(*position, text, size));
            }
            ObjectKind::Dimension { from, to, offset } => {
                let (a, b) = dimension_line(*from, *to, *offset);
                let text = format_length(from.distance(*to), doc.units);
                taken.push(text_box(a.midpoint(b), &text, default_size));
            }
            _ => {}
        }
    }
    (taken, surfaces)
}

fn ground_of(plants: &[Plant], group: &[usize]) -> f64 {
    group
        .iter()
        .map(|&i| std::f64::consts::PI * plants[i].r.powi(2))
        .sum()
}

/// The names of areas and structures, on open ground where there is any.
#[allow(clippy::too_many_arguments)]
fn area_names(
    doc: &Document,
    visible: &[&Object],
    surfaces: &[(usize, Outline)],
    crowns: &[(Point, f64)],
    plant_names: &[Rect],
    selection: &[ObjectId],
    mm_per_px: f64,
    keep_clear: &[Rect],
) -> Vec<Candidate> {
    let mut found = Vec::new();
    for (n, (i, outline)) in surfaces.iter().enumerate() {
        let o = visible[*i];
        let mut lines = vec![o.name.trim().to_string()];
        let ground = match &o.kind {
            ObjectKind::Area { shape, .. } => {
                let area = shape.filled_area();
                lines.push(format_area(area, doc.units));
                area
            }
            ObjectKind::Structure { footprint, .. } => footprint.filled_area(),
            _ => continue,
        };
        lines.retain(|l| !l.is_empty());
        if lines.is_empty() {
            continue;
        }
        let selected = selection.contains(&o.id);
        let size = block(&lines, mm_per_px);
        let spots = outline.spots();
        let near: Vec<_> = crowns
            .iter()
            .filter(|(c, r)| {
                touch(
                    outline.bounds,
                    Rect::from_center_size(*c, (2.0 * r, 2.0 * r)),
                )
            })
            .collect();
        // on open ground if there is any, else over as few plants as possible,
        // but never in the middle of one
        let mut at = None;
        let mut fewest = usize::MAX;
        for p in &spots {
            let r = Rect::from_center_size(*p, size);
            let over = near.iter().filter(|(c, cr)| distance(r, *c) < *cr).count()
                + plant_names.iter().filter(|n| touch(**n, r)).count();
            if over < fewest
                && !near.iter().any(|(c, cr)| c.distance(*p) < *cr)
                && outline.holds(r)
                && !keep_clear.iter().any(|k| touch(*k, r))
                // what is drawn later lies on top of it
                && !surfaces[n + 1..].iter().any(|(_, over)| over.covers(r))
            {
                (at, fewest) = (Some(p), over);
                if over == 0 {
                    break;
                }
            }
        }
        let at = at.or(spots.first().filter(|_| selected));
        if let Some(at) = at {
            found.push(Candidate {
                label: PlanLabel {
                    ids: vec![o.id],
                    at: *at,
                    lines,
                },
                selected,
                ground,
            });
        }
    }
    found
}

/// The most important names first, leaving out what would cover another.
fn settle(mut found: Vec<Candidate>, mut taken: Vec<Rect>, mm_per_px: f64) -> Vec<PlanLabel> {
    found.sort_by(|a, b| {
        b.selected
            .cmp(&a.selected)
            .then(b.ground.total_cmp(&a.ground))
    });
    found
        .into_iter()
        .filter_map(|c| {
            let r = Rect::from_center_size(c.label.at, block(&c.label.lines, mm_per_px));
            if !c.selected && taken.iter().any(|t| touch(*t, r)) {
                return None;
            }
            taken.push(r);
            Some(c.label)
        })
        .collect()
}

/// The names to show at this zoom, the most important first. They never
/// overlap each other, a room's name, a text label, a dimension's number or
/// anything in `keep_clear` (world mm);
/// what is selected always has its name.
pub fn plan_labels(
    doc: &Document,
    selection: &[ObjectId],
    part: Part,
    mm_per_px: f64,
    keep_clear: &[Rect],
) -> Vec<PlanLabel> {
    // every name here belongs to the garden; rooms carry their own
    if part == Part::House || !(mm_per_px.is_finite() && mm_per_px > 0.0) {
        return Vec::new();
    }
    let visible: Vec<_> = doc
        .objects
        .iter()
        .filter(|o| doc.layer(o.layer).is_some_and(|l| l.visible))
        .collect();
    let (mut taken, surfaces) = on_plan(doc, &[], &visible, mm_per_px);
    taken.extend_from_slice(keep_clear);
    let mut kinds: Vec<((&str, PlantCategory), Vec<Plant>)> = Vec::new();
    let mut kind_of: HashMap<(&str, u8), usize> = HashMap::new();
    for o in &visible {
        let (Some(plant), ObjectKind::Plant { category, .. }) = (Plant::of(o), &o.kind) else {
            continue;
        };
        let name = o.name.trim();
        if name.is_empty() {
            continue;
        }
        let at = *kind_of.entry((name, *category as u8)).or_insert_with(|| {
            kinds.push(((name, *category), Vec::new()));
            kinds.len() - 1
        });
        kinds[at].1.push(plant);
    }

    let mut found: Vec<Candidate> = Vec::new();
    for ((name, _), plants) in &kinds {
        for group in groups(plants) {
            let label = plant_label(name, plants, &group, mm_per_px, keep_clear);
            found.push(Candidate {
                selected: label.ids.iter().any(|id| selection.contains(id)),
                ground: ground_of(plants, &group),
                label,
            });
        }
    }
    // an area's name gives way to the names of its plants
    let plant_names: Vec<Rect> = found
        .iter()
        .map(|c| Rect::from_center_size(c.label.at, block(&c.label.lines, mm_per_px)))
        .collect();
    let crowns: Vec<(Point, f64)> = kinds
        .iter()
        .flat_map(|(_, plants)| plants.iter().map(|p| (p.at, p.r)))
        .collect();
    found.extend(area_names(
        doc,
        &visible,
        &surfaces,
        &crowns,
        &plant_names,
        selection,
        mm_per_px,
        keep_clear,
    ));
    settle(found, taken, mm_per_px)
}

/// The codes of a plant key on the plan. Every plant of `rows` is covered by
/// one, on a plant of its group if there is room, so each can be looked up.
/// Codes stay inside `frame`, the edges of the paper or picture.
/// With `names`, areas and structures are named around them. `wells` are where
/// stairs come up from the floor below.
pub fn code_labels(
    doc: &Document,
    wells: &[Vec<Point>],
    rows: &[KeyRow],
    names: bool,
    mm_per_px: f64,
    frame: Rect,
) -> Vec<PlanLabel> {
    if !(mm_per_px.is_finite() && mm_per_px > 0.0) {
        return Vec::new();
    }
    let visible: Vec<_> = doc
        .objects
        .iter()
        .filter(|o| doc.layer(o.layer).is_some_and(|l| l.visible))
        .collect();
    let (mut taken, surfaces) = on_plan(doc, wells, &visible, mm_per_px);
    let by_id: HashMap<ObjectId, &Object> = visible.iter().map(|o| (o.id, *o)).collect();
    let kinds: Vec<Vec<Plant>> = rows
        .iter()
        .map(|r| {
            r.ids
                .iter()
                .filter_map(|id| Plant::of(by_id.get(id)?))
                .collect()
        })
        .collect();
    let mut found: Vec<(f64, usize, Vec<usize>)> = Vec::new();
    for (k, plants) in kinds.iter().enumerate() {
        for group in groups(plants) {
            found.push((ground_of(plants, &group), k, group));
        }
    }
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut out: Vec<PlanLabel> = Vec::new();
    let mut boxes: Vec<Rect> = Vec::new();
    for (_, k, group) in found {
        let plants = &kinds[k];
        let lines = vec![counted(&rows[k].code, group.len())];
        let size = block(&lines, mm_per_px);
        let bounds = bounds_of(plants, &group);
        let middle = bounds.center();
        let mut spots: Vec<Point> = group.iter().map(|&i| plants[i].at).collect();
        spots.sort_by(|p, q| p.distance(middle).total_cmp(&q.distance(middle)));
        spots.extend([
            Point::new(middle.x, bounds.y1 + size.1 / 2.0),
            Point::new(middle.x, bounds.y0 - size.1 / 2.0),
            Point::new(bounds.x1 + size.0 / 2.0, middle.y),
            Point::new(bounds.x0 - size.0 / 2.0, middle.y),
        ]);
        let (w, h) = (bounds.width() + size.0, bounds.height() + size.1);
        spots.extend(
            [(1., 1.), (-1., 1.), (1., -1.), (-1., -1.)]
                .map(|(x, y)| Point::new(middle.x + x * w / 2.0, middle.y + y * h / 2.0)),
        );
        // inside the page, and as little as possible under what is there
        let covered = |at: Point| -> f64 {
            let r = Rect::from_center_size(at, size);
            taken.iter().map(|t| t.intersect(r).area()).sum()
        };
        let mut at = spots[0];
        let mut least = f64::INFINITY;
        for spot in spots {
            let spot = inside(frame, spot, size);
            let over = covered(spot);
            if over < least {
                (at, least) = (spot, over);
            }
            if least <= 0.0 {
                break;
            }
        }
        let r = Rect::from_center_size(at, size);
        taken.push(r);
        boxes.push(r);
        out.push(PlanLabel {
            ids: group.iter().map(|&i| plants[i].id).collect(),
            at,
            lines,
        });
    }
    if names {
        let crowns: Vec<(Point, f64)> = kinds.iter().flatten().map(|p| (p.at, p.r)).collect();
        let areas = area_names(
            doc,
            &visible,
            &surfaces,
            &crowns,
            &boxes,
            &[],
            mm_per_px,
            &boxes,
        );
        out.extend(settle(areas, taken, mm_per_px));
    }
    out
}

/// Where a copy of the plan goes.
#[derive(Clone, Debug, PartialEq)]
pub enum CopyTo {
    Picture,
    /// A plan drawn this wide on paper.
    Paper {
        width_mm: f64,
    },
}

/// The `mm_per_px` that gives a copy, `world_width` mm of garden wide,
/// names of a readable size.
pub fn copy_scale(world_width: f64, to: CopyTo) -> f64 {
    match to {
        CopyTo::Picture => world_width / PICTURE_PX,
        CopyTo::Paper { width_mm } => world_width / width_mm * PAPER_MM / LABEL_PX,
    }
}

/// How many world mm one paper mm of a copy's lettering stands for.
pub fn world_per_paper_mm(mm_per_px: f64) -> f64 {
    mm_per_px * LABEL_PX / PAPER_MM
}

/// The names as SVG, in world mm.
pub fn labels_svg(labels: &[PlanLabel], mm_per_px: f64) -> String {
    let size = LABEL_PX * mm_per_px;
    let line = LINE_PX * mm_per_px;
    let mut out = String::new();
    for l in labels {
        let first = l.at.y - (l.lines.len() as f64 - 1.0) / 2.0 * line;
        for (i, text) in l.lines.iter().enumerate() {
            let second = if i > 0 { " plan-label-size" } else { "" };
            let _ = write!(
                out,
                r#"<text class="plan-label{second}" x="{:.1}" y="{:.1}" font-size="{size}" text-anchor="middle" dominant-baseline="central">{}</text>"#,
                l.at.x,
                first + i as f64 * line,
                crate::list::escape(text),
            );
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::{doc_with, lawn_rect, plant_at};
    use loma_core::model::{AreaType, FloorFinish, StructureKind};

    fn area(area_type: AreaType, x: f64, y: f64, w: f64, h: f64) -> ObjectKind {
        ObjectKind::Area {
            area_type,
            shape: Shape::rect(Point::new(x, y), w, h),
        }
    }

    fn doc(items: Vec<(&str, ObjectKind)>) -> Document {
        let (names, kinds): (Vec<_>, Vec<_>) = items.into_iter().unzip();
        let mut d = doc_with(kinds);
        for (o, n) in d.objects.iter_mut().zip(names) {
            o.name = n.to_string();
        }
        d
    }

    fn garden(d: &Document, mm: f64) -> Vec<PlanLabel> {
        plan_labels(d, &[], Part::Garden, mm, &[])
    }

    fn lines(l: &[PlanLabel]) -> Vec<Vec<&str>> {
        l.iter()
            .map(|l| l.lines.iter().map(String::as_str).collect())
            .collect()
    }

    /// The space a label takes, by the plan's own rule of thumb.
    fn space(l: &PlanLabel, mm: f64) -> Rect {
        let chars = l.lines.iter().map(|t| t.chars().count()).max().unwrap();
        let w = (chars as f64 * 0.56 * 11.0 + 6.0) * mm;
        let h = l.lines.len() as f64 * 14.0 * mm;
        Rect::from_center_size(l.at, (w, h))
    }

    #[test]
    fn names_keep_clear_of_marks() {
        let d = doc(vec![("Rose", plant_at(0., 0., 300.))]);
        let under = garden(&d, 10.0)[0].at;
        assert!(under.y > 150.0);
        let mark = |at: Point| Rect::from_center_size(at, (140., 140.));
        let named = |picked: &[ObjectId], marks: &[Rect]| {
            plan_labels(&d, picked, Part::Garden, 10.0, marks)
                .first()
                .map(|l| l.at)
        };
        // crossed by a mark: the name goes above
        let above = named(&[], &[mark(under)]).unwrap();
        assert_eq!(above, Point::new(under.x, -under.y));
        // no room there either: none, unless the plant is selected
        let both = [mark(under), mark(above)];
        assert_eq!(named(&[], &both), None);
        assert!(named(&[d.objects[0].id], &both).is_some());
    }

    #[test]
    fn a_dot_on_the_crown_moves_no_name() {
        let d = doc(vec![("Oak", plant_at(0., 0., 3000.))]);
        let dot = crate::calendar::dot_place(&d.objects[0].kind).unwrap();
        let mark = Rect::from_center_size(dot, (140., 140.));
        let l = plan_labels(&d, &[], Part::Garden, 10.0, &[mark]);
        assert_eq!(l[0].at, Point::new(0., 0.));
    }

    #[test]
    fn a_name_on_its_crown_steps_out_for_a_mark() {
        // the crown is just wider than the name, so the dot touches its first letter
        let d = doc(vec![("Fig", plant_at(0., 0., 300.))]);
        let place = |marks: &[Rect]| plan_labels(&d, &[], Part::Garden, 10.0, marks)[0].at;
        assert_eq!(place(&[]), Point::new(0., 0.));
        let dot = crate::calendar::dot_place(&d.objects[0].kind).unwrap();
        let mark = Rect::from_center_size(dot, (140., 140.));
        let at = place(&[mark]);
        assert!(at.y > 150.0, "under the crown: {at:?}");
    }

    #[test]
    fn an_areas_name_steps_aside_for_a_mark() {
        let d = doc(vec![("Lawn", lawn_rect())]);
        let mark = Rect::from_center_size(garden(&d, 10.0)[0].at, (140., 140.));
        let l = plan_labels(&d, &[], Part::Garden, 10.0, &[mark]);
        assert!(!touch(space(&l[0], 10.0), mark));
    }

    #[test]
    fn areas_show_name_and_size() {
        let l = garden(&doc(vec![("Lawn", lawn_rect())]), 10.0);
        assert_eq!(lines(&l), vec![vec!["Lawn", "12.0 m²"]]);
        assert!(l[0].at.distance(Point::new(2000., 1500.)) < 1.0);
    }

    #[test]
    fn structures_show_only_a_name() {
        let shed = ObjectKind::Structure {
            kind: StructureKind::Shed,
            footprint: Shape::rect(Point::ZERO, 3000., 2000.),
            height: 2200.,
        };
        assert_eq!(
            lines(&garden(&doc(vec![("Shed", shed)]), 10.0)),
            vec![vec!["Shed"]]
        );
    }

    #[test]
    fn neighbours_of_one_kind_share_a_label() {
        // five plants 400 wide with 300 between them, and one 3 m further on
        let mut items: Vec<_> = (0..5)
            .map(|i| ("Lavender", plant_at(i as f64 * 700., 0., 400.)))
            .collect();
        items.push(("Lavender", plant_at(2800. + 3400., 0., 400.)));
        let d = doc(items);
        let l = garden(&d, 5.0);
        assert_eq!(lines(&l), vec![vec!["Lavender × 5"], vec!["Lavender"]]);
        assert_eq!(l[0].ids.len(), 5);
        assert!((l[0].at.x - 1400.).abs() < 1.0);
        assert!(space(&l[0], 5.0).y0 >= 200.0, "under the row, not on it");
    }

    #[test]
    fn different_plants_side_by_side_keep_their_own_names() {
        let d = doc(vec![
            ("Lavender", plant_at(0., 0., 400.)),
            ("Sage", plant_at(700., 0., 400.)),
        ]);
        assert_eq!(garden(&d, 2.0).len(), 2);
    }

    #[test]
    fn a_wide_plant_has_its_name_on_it() {
        let d = doc(vec![("Oak", plant_at(1000., 1000., 5000.))]);
        assert_eq!(garden(&d, 10.0)[0].at, Point::new(1000., 1000.));
    }

    #[test]
    fn labels_that_dont_fit_are_left_out() {
        let d = doc(vec![("Bed", area(AreaType::Bed, 0., 0., 500., 500.))]);
        assert!(garden(&d, 20.0).is_empty());
        assert_eq!(garden(&d, 2.0).len(), 1);
    }

    #[test]
    fn bigger_things_win_and_nothing_overlaps() {
        let mut items = vec![("Lawn", area(AreaType::Lawn, 0., 0., 20_000., 10_000.))];
        for i in 0..200 {
            let (x, y) = ((i % 20) as f64 * 1000., (i / 20) as f64 * 1000.);
            items.push((["Rose", "Sage", "Iris"][i % 3], plant_at(x, y, 300.)));
        }
        let d = doc(items);
        let l = garden(&d, 20.0);
        assert!(l.iter().any(|l| l.lines[0] == "Lawn"));
        assert!(l.len() > 5);
        for (i, a) in l.iter().enumerate() {
            for b in &l[i + 1..] {
                assert!(!touch(space(a, 20.), space(b, 20.)), "{a:?} on {b:?}");
            }
        }
    }

    #[test]
    fn an_area_is_named_where_it_can_be_seen() {
        // a terrace covers the middle of the lawn: the lawn's name moves off it
        let d = doc(vec![
            ("Lawn", area(AreaType::Lawn, 0., 0., 10_000., 10_000.)),
            (
                "Terrace",
                area(AreaType::Paving, 3000., 3000., 4000., 4000.),
            ),
        ]);
        let l = garden(&d, 10.0);
        assert_eq!(l.len(), 2);
        let lawn = l.iter().find(|l| l.lines[0] == "Lawn").unwrap();
        assert!(!touch(
            space(lawn, 10.),
            Rect::new(3000., 3000., 7000., 7000.)
        ));
        // a U-shaped lawn is named on the grass, not in the gap
        let p = |x: f64, y: f64| Point::new(x, y);
        let u = Shape::polyline(
            &[
                p(0., 0.),
                p(9000., 0.),
                p(9000., 9000.),
                p(7000., 9000.),
                p(7000., 1500.),
                p(2000., 1500.),
                p(2000., 9000.),
                p(0., 9000.),
            ],
            true,
        );
        let kind = ObjectKind::Area {
            area_type: AreaType::Lawn,
            shape: u.clone(),
        };
        let l = garden(&doc(vec![("Lawn", kind)]), 10.0);
        assert!(u.contains(l[0].at));
    }

    #[test]
    fn an_areas_name_keeps_off_the_plants() {
        // a rose in the middle of the bed: the bed's name goes beside it
        let bed = area(AreaType::Bed, 0., 0., 4000., 3000.);
        let d = doc(vec![
            ("Bed", bed.clone()),
            ("Rose", plant_at(2000., 1500., 1200.)),
        ]);
        let l = garden(&d, 10.0);
        let name = l.iter().find(|l| l.lines[0] == "Bed").unwrap();
        assert!(!touch(
            space(name, 10.),
            Rect::new(1400., 900., 2600., 2100.)
        ));
        // under a tree that hides all of it, it has none, unless selected
        let d = doc(vec![("Bed", bed), ("Oak", plant_at(2000., 1500., 9000.))]);
        assert_eq!(lines(&garden(&d, 10.0)), vec![vec!["Oak"]]);
        let l = plan_labels(&d, &[d.objects[0].id], Part::Garden, 10.0, &[]);
        assert!(l.iter().any(|l| l.lines[0] == "Bed"));
    }

    #[test]
    fn an_areas_name_leaves_room_for_its_plants_names() {
        // a narrow bed full of tomatoes, with open ground only at its end
        let d = doc(vec![
            ("Bed", area(AreaType::Bed, 0., 0., 1200., 3600.)),
            ("Tomato", plant_at(600., 400., 560.)),
            ("Tomato", plant_at(600., 1200., 560.)),
            ("Tomato", plant_at(600., 2000., 560.)),
            ("Tomato", plant_at(600., 2800., 560.)),
        ]);
        let l = garden(&d, 12.0);
        let names: Vec<_> = l.iter().map(|l| l.lines[0].as_str()).collect();
        assert!(names.contains(&"Tomato × 4"), "{names:?}");
        assert!(names.contains(&"Bed"), "{names:?}");
    }

    #[test]
    fn selected_plants_always_have_a_label() {
        let d = doc(vec![
            (
                "Lawn",
                area(AreaType::Lawn, -5000., -5000., 10_000., 10_000.),
            ),
            ("Rose", plant_at(0., 0., 300.)),
            ("Sage", plant_at(100., 0., 300.)),
        ]);
        let picked = [d.objects[1].id, d.objects[2].id];
        let l = plan_labels(&d, &picked, Part::Garden, 20.0, &[]);
        for id in picked {
            assert!(l.iter().any(|l| l.ids.contains(&id)));
        }
    }

    #[test]
    fn hidden_layers_and_the_house_part_have_no_labels() {
        let mut d = doc(vec![
            ("Lawn", lawn_rect()),
            ("Rose", plant_at(9000., 0., 300.)),
        ]);
        assert!(plan_labels(&d, &[], Part::House, 10.0, &[]).is_empty());
        d.layers[0].visible = false;
        let all: Vec<_> = d.objects.iter().map(|o| o.id).collect();
        assert!(plan_labels(&d, &all, Part::Garden, 10.0, &[]).is_empty());
    }

    #[test]
    fn labels_keep_clear_of_room_names() {
        let room = ObjectKind::Room {
            shape: Shape::rect(Point::ZERO, 4000., 3000.),
            holes: vec![],
            floor: FloorFinish::Wood,
            height: 2500.,
            seed: None,
        };
        // a planter exactly over the room's name
        let bed = area(AreaType::Bed, 1000., 800., 2000., 1400.);
        let d = doc(vec![("Kitchen", room), ("Bed", bed.clone())]);
        assert!(garden(&d, 5.0).is_empty());
        assert_eq!(garden(&doc(vec![("Bed", bed)]), 5.0).len(), 1);
    }

    #[test]
    fn odd_sizes_and_empty_names_give_no_label_and_no_panic() {
        let mut d = doc(vec![
            ("  ", plant_at(0., 0., 300.)),
            ("Rose", plant_at(0., 5000., 0.)),
            ("Sage", plant_at(0., 0., 300.)),
        ]);
        // a command would refuse this; a damaged file might hold it
        d.objects[2].kind = plant_at(f64::NAN, 0., 300.);
        let l = garden(&d, 5.0);
        assert_eq!(lines(&l), vec![vec!["Rose"]]);
        assert!(garden(&d, 0.0).is_empty());
        assert!(garden(&d, f64::NAN).is_empty());
    }

    #[test]
    fn five_hundred_plants_are_quick() {
        let names = ["Rose", "Sage", "Iris", "Lavender"];
        let items = (0..500)
            .map(|i| {
                let (x, y) = ((i % 25) as f64 * 500., (i / 25) as f64 * 500.);
                (names[i % 4], plant_at(x, y, 400.))
            })
            .collect();
        let d = doc(items);
        let start = std::time::Instant::now();
        let l = garden(&d, 5.0);
        assert!(!l.is_empty());
        assert!(start.elapsed().as_millis() < 50, "{:?}", start.elapsed());
    }

    #[test]
    fn names_in_copies_are_sized_for_the_copy() {
        // on paper 2.1 mm high: at 1:100, a page 120 mm wide shows 12 m
        let mm = copy_scale(12_000., CopyTo::Paper { width_mm: 120. });
        assert!((mm * LABEL_PX - 210.).abs() < 1e-6);
        // a picture has room for the same names whatever the garden's size
        for w in [6000., 60_000.] {
            assert!((w / copy_scale(w, CopyTo::Picture) - 1400.).abs() < 1e-6);
        }
    }

    #[test]
    fn labels_svg_escapes_names() {
        let l = PlanLabel {
            ids: vec![],
            at: Point::ZERO,
            lines: vec!["Tom & \"Jo\" <3".into()],
        };
        let svg = labels_svg(&[l], 1.0);
        assert!(svg.contains("Tom &amp; &quot;Jo&quot; &lt;3"), "{svg}");
    }

    #[test]
    fn labels_svg_sizes_text_for_its_scale() {
        let l = PlanLabel {
            ids: vec![],
            at: Point::new(100., 200.),
            lines: vec!["Lawn".into(), "12.0 m²".into()],
        };
        let svg = labels_svg(&[l], 20.0);
        assert!(svg.contains("font-size=\"220\""), "{svg}");
        assert!(svg.contains("class=\"plan-label"), "{svg}");
        assert!(svg.contains("Lawn") && svg.contains("12.0 m²"));
    }

    fn codes(d: &Document, names: bool, mm: f64) -> Vec<PlanLabel> {
        let all = Rect::new(-1e6, -1e6, 1e6, 1e6);
        code_labels(d, &[], &crate::plant_key::key_rows(d), names, mm, all)
    }

    #[test]
    fn every_plant_is_covered_by_exactly_one_code() {
        let names = ["Lavender", "Hosta", "", "Rose", "Fern", "Laurel", "Sage"];
        let items = (0..500)
            .map(|i| {
                let (x, y) = ((i % 25) as f64 * 450., (i / 25) as f64 * 450.);
                (
                    names[i * 7 % 11 % 7],
                    plant_at(x, y, 300. + (i % 5) as f64 * 200.),
                )
            })
            .collect();
        let d = doc(items);
        let mut got: Vec<_> = codes(&d, true, 9.0)
            .into_iter()
            .flat_map(|l| l.ids)
            .map(|id| id.0)
            .collect();
        let mut want: Vec<_> = d.objects.iter().map(|o| o.id.0).collect();
        got.sort();
        want.sort();
        assert_eq!(got, want);
    }

    #[test]
    fn a_group_shows_its_code_and_count_on_one_of_its_plants() {
        let d = doc((0..5)
            .map(|i| ("Lavender", plant_at(i as f64 * 700., 0., 400.)))
            .collect());
        let l = codes(&d, false, 5.0);
        assert_eq!(lines(&l), vec![vec!["La × 5"]]);
        assert_eq!(l[0].at, Point::new(1400., 0.));
    }

    #[test]
    fn codes_keep_apart_when_there_is_room() {
        let d = doc(vec![
            ("Lavender", plant_at(0., 0., 300.)),
            ("Sage", plant_at(120., 0., 300.)),
            ("Rose", plant_at(60., 60., 300.)),
        ]);
        let l = codes(&d, false, 8.0);
        assert_eq!(l.len(), 3);
        for i in 0..3 {
            for j in 0..i {
                assert!(!touch(space(&l[i], 8.0), space(&l[j], 8.0)), "{i} {j}");
            }
        }
    }

    #[test]
    fn a_plant_with_no_room_still_has_its_code() {
        let names = [
            "Ash", "Box", "Cedar", "Dill", "Elm", "Fern", "Gorse", "Holly",
        ];
        let d = doc(names.map(|n| (n, plant_at(0., 0., 100.))).to_vec());
        assert_eq!(codes(&d, false, 50.0).len(), names.len());
    }

    #[test]
    fn areas_follow_the_names_switch_and_codes_do_not() {
        let d = doc(vec![
            ("Lawn", lawn_rect()),
            ("Oak", plant_at(2000., 1500., 600.)),
        ]);
        assert_eq!(lines(&codes(&d, false, 10.0)), vec![vec!["Oa"]]);
        let l = codes(&d, true, 10.0);
        assert_eq!(lines(&l), vec![vec!["Oa"], vec!["Lawn", "12.0 m²"]]);
        assert!(!touch(space(&l[0], 10.0), space(&l[1], 10.0)));
    }

    /// World mm of one label px at 1:`scale` on paper.
    fn at_scale(scale: f64) -> f64 {
        scale * PAPER_MM / LABEL_PX
    }

    #[test]
    fn codes_stay_inside_the_page() {
        let row = |name, y| (0..70).map(move |i| (name, plant_at(i as f64 * 400., y, 300.)));
        let d = doc(row("Lavender", 0.).chain(row("Hosta", 900.)).collect());
        let mm = at_scale(500.);
        let frame = Rect::new(-650., -650., 28_250., 1_550.);
        let l = code_labels(&d, &[], &crate::plant_key::key_rows(&d), false, mm, frame);
        assert_eq!(l.len(), 2);
        for label in &l {
            let r = space(label, mm);
            assert_eq!(r.union(frame), frame, "{:?}", label.lines);
        }
    }

    #[test]
    fn crowded_codes_hide_each_other_as_little_as_they_can() {
        let names = [
            "Ash", "Box", "Cedar", "Dill", "Elm", "Fern", "Gorse", "Hosta", "Iris", "Jasmine",
            "Kale",
        ];
        let d = doc((0..500)
            .map(|i| {
                let at = (
                    (i % 25) as f64 * 800. + (i * 37 % 11) as f64 * 60.,
                    (i / 25) as f64 * 800. + (i * 53 % 13) as f64 * 50.,
                );
                (
                    names[((i * 2_654_435_761) >> 7) % 11],
                    plant_at(at.0, at.1, 500.),
                )
            })
            .collect());
        let mm = at_scale(250.);
        let boxes: Vec<Rect> = codes(&d, false, mm).iter().map(|l| space(l, mm)).collect();
        // codes of which more than half lies under another code
        let hidden = (0..boxes.len())
            .filter(|&i| {
                (0..boxes.len())
                    .any(|j| i != j && boxes[i].intersect(boxes[j]).area() > boxes[i].area() / 2.)
            })
            .count();
        assert!(hidden * 10 < boxes.len(), "{hidden} of {}", boxes.len());
    }
}
