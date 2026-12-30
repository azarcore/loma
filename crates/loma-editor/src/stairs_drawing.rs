//! Stairs on the plan: their steps, an arrow with "Up" or "Down", and, on the
//! floor they start from, a break where the plan cuts them, dashed above it.

use kurbo::{BezPath, Vec2};
use loma_core::geometry::{Point, Shape, StairPlan};
use loma_core::model::{Color, Object, ObjectKind, StairStyle};

use crate::plan_labels::text_width;
use crate::render::{RenderItem, RenderShape};
use crate::strings::EN;

const FILL: Color = Color(250, 248, 242, 255);
const INK: Color = Color(96, 98, 92, 255);
/// A plan looks down from this high (mm): steps above it are over your head.
const CUT: f64 = 1200.0;

/// From which floor stairs are looked at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Seen {
    /// The one they start from.
    FromTheirFloor,
    /// The one they lead to.
    FromAbove,
}

/// Which tread is the landing; none on straight stairs.
fn landing(plan: &StairPlan, style: StairStyle) -> Option<usize> {
    let first = &plan.treads[0].outline;
    let (width, going) = (first[0].distance(first[1]), first[1].distance(first[2]));
    let flight = plan.walk[0].distance(plan.walk[1]) - width / 2.0;
    (style != StairStyle::Straight).then(|| (flight / going).round() as usize)
}

/// How far up the walking line each tread starts, and after the last one, its
/// end (mm).
fn along(plan: &StairPlan, landing: Option<usize>) -> Vec<f64> {
    let whole: f64 = plan.walk.windows(2).map(|w| w[0].distance(w[1])).sum();
    let first = &plan.treads[0].outline;
    let going = first[1].distance(first[2]);
    let flights = (plan.treads.len() - 1) as f64 * going;
    let mut at = 0.0;
    let mut out = vec![0.0];
    for i in 0..plan.treads.len() {
        at += if Some(i) == landing {
            whole - flights
        } else {
            going
        };
        out.push(at);
    }
    out
}

/// The part of the walking line from `a` to `b` mm along it.
fn stretch(walk: &[Point], a: f64, b: f64) -> Vec<Point> {
    let mut out = Vec::new();
    let mut from = 0.0;
    for w in walk.windows(2) {
        let len = w[0].distance(w[1]);
        let to = from + len;
        if len > 0.0 && b > from && a < to {
            if out.is_empty() {
                out.push(w[0].lerp(w[1], ((a - from) / len).max(0.0)));
            }
            out.push(w[0].lerp(w[1], ((b - from) / len).min(1.0)));
        }
        from = to;
    }
    out
}

/// `line` with an arrow's head at its end.
fn arrow(line: &[Point], head: f64) -> BezPath {
    let mut p = BezPath::new();
    let [.., before, tip] = line else { return p };
    p.move_to(line[0]);
    line[1..].iter().for_each(|q| p.line_to(*q));
    let back = (*before - *tip) / before.distance(*tip).max(1e-9);
    let side = Vec2::new(-back.y, back.x);
    p.move_to(*tip + (back + side * 0.5) * head);
    p.line_to(*tip);
    p.line_to(*tip + (back - side * 0.5) * head);
    p
}

/// A line across the step `ring`, with a kink in the middle, a little past
/// both its sides.
fn break_line(ring: &[Point]) -> BezPath {
    let (a, b) = (ring[0], ring[2]);
    let v = b - a;
    let n = Vec2::new(-v.y, v.x) / v.hypot().max(1e-9);
    let at = |t: f64, off: f64| a + v * t + n * off;
    let mut p = BezPath::new();
    p.move_to(at(-0.05, 0.0));
    for (t, off) in [
        (0.45, 0.0),
        (0.48, 70.0),
        (0.52, -70.0),
        (0.55, 0.0),
        (1.05, 0.0),
    ] {
        p.line_to(at(t, off));
    }
    p
}

pub(crate) fn items(o: &Object, plan: &StairPlan, seen: Seen, selected: bool) -> Vec<RenderItem> {
    let ObjectKind::Stairs { style, .. } = o.kind else {
        return Vec::new();
    };
    let item = |shape, class| RenderItem {
        id: o.id,
        shape,
        fill: None,
        stroke: Some(INK),
        stroke_width: None,
        selected: false,
        class,
        faded: false,
    };
    let open = |p: &BezPath| RenderShape::Path {
        d: p.to_svg(),
        closed: false,
    };
    let mut out = vec![RenderItem {
        fill: o.style.fill.or(Some(FILL)),
        selected,
        ..item(
            RenderShape::Path {
                d: Shape::polyline(&plan.outline, true).to_bez_path().to_svg(),
                closed: true,
            },
            "stairs",
        )
    }];

    // the step the plan cuts through; none seen from above
    let cut = match seen {
        Seen::FromTheirFloor => plan.treads.iter().position(|t| t.top > CUT),
        Seen::FromAbove => None,
    };
    let turn = landing(plan, style);
    let is_above = |i: usize| cut.is_some_and(|c| i > c);
    let (mut whole, mut above) = (BezPath::new(), BezPath::new());
    for (i, t) in plan.treads.iter().enumerate() {
        let p = if is_above(i) { &mut above } else { &mut whole };
        let r = &t.outline;
        if i > 0 {
            p.move_to(r[0]);
            p.line_to(r[1]);
        }
        // the inner sides of a U's flights, with a gap between them
        if style == StairStyle::U && Some(i) != turn {
            p.move_to(r[1]);
            p.line_to(r[2]);
        }
    }
    for (p, class) in [(&whole, "stairs-treads"), (&above, "stairs-above")] {
        if !p.elements().is_empty() {
            out.push(item(open(p), class));
        }
    }
    if let Some(c) = cut {
        out.push(item(
            open(&break_line(&plan.treads[c].outline)),
            "stairs-break",
        ));
    }

    let steps = along(plan, turn);
    let end = steps[steps.len() - 1];
    let first = &plan.treads[0].outline;
    let width = first[0].distance(first[1]);
    let size = (width * 0.2).clamp(140.0, 260.0);
    // the word is where the arrow starts
    let (word, line) = match seen {
        Seen::FromTheirFloor => (
            EN.stairs_up,
            stretch(&plan.walk, 0.0, steps[cut.unwrap_or(steps.len() - 1)]),
        ),
        Seen::FromAbove => {
            let mut down = stretch(&plan.walk, 0.0, end);
            down.reverse();
            (EN.stairs_down, down)
        }
    };
    let dir = match line.as_slice() {
        [a, b, ..] => (*b - *a) / a.distance(*b).max(1e-9),
        _ => return out,
    };
    // half the word, along the arrow
    let half = (dir.x * text_width(word, size)).abs() / 2.0 + (dir.y * size * 1.2).abs() / 2.0;
    let len: f64 = line.windows(2).map(|w| w[0].distance(w[1])).sum();
    let from = 2.0 * half + 80.0;
    let shaft = stretch(&line, from.min(len * 0.6), len);
    out.push(item(open(&arrow(&shaft, size * 0.7)), "stairs-arrow"));
    out.push(RenderItem {
        stroke: None,
        ..item(
            RenderShape::Text {
                at: line[0] + dir * (half + 40.0),
                text: word.to_string(),
                size,
            },
            "stairs-word",
        )
    });
    out
}
