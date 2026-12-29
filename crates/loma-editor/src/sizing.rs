//! Exact sizes typed while drawing: where a typed length, angle, width or
//! depth puts the next point.

use kurbo::{Rect, Vec2};
use loma_core::geometry::Point;

use crate::inspector::FieldError;

/// What the person typed that is usable: a length in mm, an angle in radians.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Held {
    pub length: Option<f64>,
    pub angle: Option<f64>,
}

/// Closer than this (mm) to the last point, the pointer gives no direction.
const NO_DIRECTION: f64 = 1e-6;

/// The unit direction from `a` to `b`, if they are apart.
fn direction(a: Point, b: Point) -> Option<Vec2> {
    let d = b - a;
    (d.hypot() > NO_DIRECTION).then(|| d.normalize())
}

fn turned(v: Vec2, angle: f64) -> Vec2 {
    let (sin, cos) = angle.sin_cos();
    Vec2::new(v.x * cos - v.y * sin, v.x * sin + v.y * cos)
}

/// The way the last piece ran, and which side the corner before it turned to
/// (1 clockwise on the plan, which is also what a first corner does).
fn last_piece(placed: &[Point]) -> Option<(Vec2, f64)> {
    let [.., a, b] = placed else { return None };
    let along = direction(*a, *b)?;
    let turn = match placed {
        [.., o, a, b] if (*a - *o).cross(*b - *a) < 0.0 => -1.0,
        _ => 1.0,
    };
    Some((along, turn))
}

/// Where the next point goes. `placed` has at least one point; `aim` is the
/// snapped pointer. Without a direction from the pointer the first piece goes
/// right and later ones straight on.
pub(crate) fn next_point(placed: &[Point], aim: Option<Point>, held: Held) -> Point {
    let Some(&last) = placed.last() else {
        return aim.unwrap_or_default();
    };
    if held == Held::default() {
        return aim.unwrap_or(last);
    }
    let before = last_piece(placed);
    let pointer = aim.and_then(|p| direction(last, p));
    let way = match (held.angle, before) {
        // y points down on the plan, and 90° is up
        (Some(angle), None) => Vec2::new(angle.cos(), -angle.sin()),
        (Some(angle), Some((along, turn))) => {
            let side = pointer
                .map(|d| along.cross(d))
                .filter(|c| c.abs() > 1e-9)
                .map_or(turn, f64::signum);
            turned(-along, -side * angle)
        }
        (None, _) => pointer
            .or(before.map(|(along, _)| along))
            .unwrap_or(Vec2::new(1.0, 0.0)),
    };
    let length = held
        .length
        .unwrap_or_else(|| aim.map_or(0.0, |p| last.distance(p)));
    last + way * length
}

/// The box from `start`, on the pointer's side (right and down without one).
/// None when a side is neither typed nor given by the pointer. `square` makes
/// both sides the typed one, or the pointer's longer one.
pub(crate) fn held_box(
    start: Point,
    aim: Option<Point>,
    width: Option<f64>,
    depth: Option<f64>,
    square: bool,
) -> Option<Rect> {
    let d = aim.map(|p| p - start);
    let sign = |v: f64| if v < 0.0 { -1.0 } else { 1.0 };
    let longer = d.map(|d| d.x.abs().max(d.y.abs()));
    let (w, h) = if square {
        (width.or(depth).or(longer)?, depth.or(width).or(longer)?)
    } else {
        (
            width.or(d.map(|d| d.x.abs()))?,
            depth.or(d.map(|d| d.y.abs()))?,
        )
    };
    let d = d.unwrap_or_default();
    let across = Vec2::new(sign(d.x) * w, sign(d.y) * h);
    Some(Rect::from_points(start, start + across))
}

/// The angle (degrees) of the piece from the last point to `to`: its direction
/// on the plan for the first piece (0 right, 90 up), and the corner with the
/// piece before for later ones.
pub(crate) fn angle_at(placed: &[Point], to: Point) -> Option<f64> {
    let way = direction(*placed.last()?, to)?;
    let degrees = match last_piece(placed) {
        None => (-way.y).atan2(way.x).to_degrees().rem_euclid(360.0),
        Some((along, _)) => {
            let back = -along;
            back.cross(way).atan2(back.dot(way)).abs().to_degrees()
        }
    };
    Some(degrees)
}

/// A typed angle ("90", "90°", "89,5") in radians. Only a first piece can be at 0°.
pub(crate) fn parse_angle(text: &str, first: bool) -> Result<f64, FieldError> {
    let text = text.trim();
    let text = text.strip_suffix('°').unwrap_or(text).trim();
    let degrees: f64 = text
        .replace(',', ".")
        .parse()
        .map_err(|_| FieldError::NotAnAngle)?;
    let possible = degrees < 360.0 && (degrees > 0.0 || (first && degrees == 0.0));
    possible
        .then(|| degrees.to_radians())
        .ok_or(FieldError::NotAnAngle)
}

#[cfg(test)]
mod tests {
    use super::*;
    use loma_core::geometry::Shape;

    fn p(x: f64, y: f64) -> Point {
        Point::new(x, y)
    }

    fn held(length: Option<f64>, degrees: Option<f64>) -> Held {
        Held {
            length,
            angle: degrees.map(f64::to_radians),
        }
    }

    #[track_caller]
    fn next(placed: &[Point], aim: Option<Point>, held: Held, want: Point) {
        let got = next_point(placed, aim, held);
        assert!(got.distance(want) < 1e-6, "{got:?}, not {want:?}");
    }

    #[test]
    fn length_holds_and_the_pointer_gives_the_direction() {
        let h = held(Some(1000.), None);
        next(&[p(0., 0.)], Some(p(300., 400.)), h, p(600., 800.));
        // nothing typed: the pointer decides
        let none = Held::default();
        next(&[p(0., 0.)], Some(p(300., 400.)), none, p(300., 400.));
    }

    #[test]
    fn the_first_angle_is_the_direction_on_the_plan() {
        let aim = Some(p(-70., 30.));
        for (degrees, want) in [
            (0., p(1000., 0.)),
            (90., p(0., -1000.)),
            (180., p(-1000., 0.)),
        ] {
            next(&[p(0., 0.)], aim, held(Some(1000.), Some(degrees)), want);
        }
    }

    #[test]
    fn a_later_angle_is_the_corner_and_the_pointer_picks_the_side() {
        let placed = [p(0., 0.), p(4000., 0.)];
        let (below, above) = (Some(p(3900., 500.)), Some(p(3900., -500.)));
        let square = held(Some(3000.), Some(90.));
        next(&placed, below, square, p(4000., 3000.));
        next(&placed, above, square, p(4000., -3000.));
        let reflex = held(Some(3000.), Some(270.));
        next(&placed, below, reflex, p(4000., -3000.));
    }

    #[test]
    fn only_an_angle_takes_the_length_from_the_pointer() {
        let h = held(None, Some(0.));
        next(&[p(0., 0.)], Some(p(300., 400.)), h, p(500., 0.));
    }

    #[test]
    fn without_a_pointer_direction_it_goes_right_then_straight_on() {
        next(&[p(0., 0.)], None, held(Some(1000.), None), p(1000., 0.));
        let placed = [p(0., 0.), p(0., 1000.)];
        let on_the_last = Some(p(0., 1000.));
        next(&placed, on_the_last, held(Some(500.), None), p(0., 1500.));
    }

    #[test]
    fn without_a_pointer_the_corner_turns_as_the_last_one_did() {
        let first = [p(0., 0.), p(4000., 0.)];
        next(&first, None, held(Some(3000.), Some(90.)), p(4000., 3000.));
        let turned_up = [p(0., 0.), p(4000., 0.), p(4000., -3000.)];
        next(
            &turned_up,
            None,
            held(Some(4000.), Some(90.)),
            p(0., -3000.),
        );
    }

    #[test]
    fn boxes_take_the_typed_sides_and_the_pointers_side() {
        let start = p(1000., 1000.);
        let (w, d) = (Some(3000.), Some(2000.));
        let up_left = Some(p(500., 400.));
        assert_eq!(
            held_box(start, up_left, w, d, false),
            Some(Rect::new(-2000., -1000., 1000., 1000.))
        );
        assert_eq!(
            held_box(start, None, w, d, false),
            Some(Rect::new(1000., 1000., 4000., 3000.))
        );
        let aim = Some(p(1500., 1800.));
        assert_eq!(
            held_box(start, aim, w, None, false),
            Some(Rect::new(1000., 1000., 4000., 1800.))
        );
        assert_eq!(held_box(start, None, w, None, false), None);
        assert_eq!(
            held_box(start, None, w, None, true),
            Some(Rect::new(1000., 1000., 4000., 4000.))
        );
        // nothing typed: the box the pointer makes, square with Shift
        assert_eq!(
            held_box(start, aim, None, None, true),
            Some(Rect::new(1000., 1000., 1800., 1800.))
        );
    }

    #[test]
    fn angles_read_back() {
        let at = |placed: &[Point], to| angle_at(placed, to).map(|a| (a * 1e6).round() / 1e6);
        assert_eq!(at(&[p(0., 0.)], p(0., -5.)), Some(90.));
        assert_eq!(at(&[p(0., 0.)], p(0., 5.)), Some(270.));
        assert_eq!(at(&[p(0., 0.)], p(5., 0.)), Some(0.));
        assert_eq!(at(&[p(0., 0.), p(4., 0.)], p(4., 3.)), Some(90.));
        assert_eq!(at(&[p(0., 0.), p(4., 0.)], p(4., 0.)), None);
    }

    #[test]
    fn angles_parse() {
        for (text, degrees) in [("90", 90.), ("90°", 90.), (" 89,5 ", 89.5)] {
            for first in [true, false] {
                let got = parse_angle(text, first).unwrap();
                assert!((got - f64::to_radians(degrees)).abs() < 1e-12, "{text}");
            }
        }
        assert_eq!(parse_angle("0", true), Ok(0.));
        assert_eq!(parse_angle("0", false), Err(FieldError::NotAnAngle));
        for wrong in ["360", "-5", "abc", "", "inf", "nan"] {
            assert_eq!(parse_angle(wrong, true), Err(FieldError::NotAnAngle));
        }
    }

    #[test]
    fn typed_corners_match_the_properties_panel() {
        let mut pts = vec![p(0., 0.)];
        for (length, angle) in [(4000., None), (3000., Some(90.)), (4000., Some(90.))] {
            let to = next_point(&pts, None, held(Some(length), angle));
            pts.push(to);
        }
        let shape = Shape::polyline(&pts, true);
        for corner in 0..4 {
            let angle = shape.corner_angle(corner).unwrap().to_degrees();
            assert!((angle - 90.).abs() < 1e-6, "{corner}: {angle}");
        }
    }
}
