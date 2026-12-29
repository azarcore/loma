//! Exact sizes typed while drawing: where a typed length, angle, width or
//! depth puts the next point.

use kurbo::{Rect, Vec2};
use loma_core::geometry::Point;
use loma_core::units::{UnitSystem, format_length, parse_length};

use crate::inspector::{FieldError, format_degrees};
use crate::state::{EditorState, Gesture};
use crate::tools::ToolKind;

/// What the person typed that is usable: a length in mm, an angle in radians.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Held {
    pub length: Option<f64>,
    pub angle: Option<f64>,
}

impl Held {
    pub(crate) const NONE: Held = Held {
        length: None,
        angle: None,
    };
}

/// What is being sized.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SizeKind {
    /// The next piece of a line or shape: its length and angle.
    Piece,
    /// A rectangle or oval: its width and depth.
    Box,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SizeField {
    First,
    Second,
}

/// What is typed in the size box, and what is wrong with it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SizeEntry {
    pub first: String,
    pub second: String,
    pub error: Option<(SizeField, FieldError)>,
}

/// A typed length in mm; None when the field is empty.
fn length_in(text: &str, units: UnitSystem) -> Result<Option<f64>, FieldError> {
    if text.trim().is_empty() {
        return Ok(None);
    }
    match parse_length(text, units) {
        Ok(mm) if mm > 0.0 => Ok(Some(mm)),
        Ok(_) => Err(FieldError::MustBePositive),
        Err(_) => Err(FieldError::NotALength),
    }
}

impl EditorState {
    /// What a typed size would set now; None when nothing can be typed.
    pub fn size_kind(&self) -> Option<SizeKind> {
        match &self.gesture {
            Gesture::Poly { points, .. } if !points.is_empty() => Some(SizeKind::Piece),
            Gesture::TwoPoints { points }
                if points.len() == 1 && self.tool == ToolKind::Dimension =>
            {
                Some(SizeKind::Piece)
            }
            Gesture::DragShape { .. } => Some(SizeKind::Box),
            _ => None,
        }
    }

    /// What is typed so far, while the size box is open.
    pub fn size_entry(&self) -> Option<&SizeEntry> {
        self.size.as_ref()
    }

    /// What the pointer gives now, to show in the empty fields.
    pub fn live_size(&self) -> Option<(String, String)> {
        self.live_size.clone()
    }

    /// Where on the plan the size box belongs: by the pointer, or else by the
    /// last point.
    pub fn size_anchor(&self) -> Option<Point> {
        let last = match &self.gesture {
            Gesture::Poly { points, .. } | Gesture::TwoPoints { points } => points.last().copied(),
            Gesture::DragShape { start, .. } => Some(*start),
            _ => None,
        };
        self.aim.map(|(p, _)| p).or(last)
    }

    /// Open the size box with `first` typed already.
    pub fn open_size(&mut self, first: &str) {
        if self.size.is_none() && self.size_kind().is_some() {
            self.size = Some(SizeEntry {
                first: first.to_string(),
                ..SizeEntry::default()
            });
            crate::draw::refresh(self);
        }
    }

    pub fn type_size(&mut self, field: SizeField, text: &str) {
        let Some(entry) = &mut self.size else { return };
        match field {
            SizeField::First => entry.first = text.to_string(),
            SizeField::Second => entry.second = text.to_string(),
        }
        entry.error = None;
        crate::draw::refresh(self);
    }

    /// Close the box and forget what was typed; the drawing goes on.
    pub fn close_size(&mut self) {
        if self.size.take().is_some() {
            crate::draw::refresh(self);
        }
    }

    /// Enter in the box: place the point or shape at the typed size.
    pub fn place_size(&mut self, now_ms: i64) {
        match self.checked_size() {
            Some(Held::NONE) => self.close_size(),
            Some(_) => crate::draw::place(self, now_ms),
            None => {}
        }
    }

    /// The two fields read: lengths in mm, an angle in radians.
    fn read_size(&self) -> [Result<Option<f64>, FieldError>; 2] {
        let Some(entry) = &self.size else {
            return [Ok(None), Ok(None)];
        };
        let units = self.doc().units;
        let second = match self.size_kind() {
            Some(SizeKind::Piece) if entry.second.trim().is_empty() => Ok(None),
            Some(SizeKind::Piece) => {
                parse_angle(&entry.second, self.points_placed() == 1).map(Some)
            }
            _ => length_in(&entry.second, units),
        };
        [length_in(&entry.first, units), second]
    }

    /// What is typed and usable so far (width and depth for a box).
    pub(crate) fn held(&self) -> Held {
        let [first, second] = self.read_size().map(|r| r.ok().flatten());
        Held {
            length: first,
            angle: second,
        }
    }

    /// Like `held`, but a wrong entry gives None and says why in the box.
    pub(crate) fn checked_size(&mut self) -> Option<Held> {
        let [first, second] = self.read_size();
        for (field, read) in [(SizeField::First, &first), (SizeField::Second, &second)] {
            if let Err(e) = read {
                self.size_error(field, e.clone());
                return None;
            }
        }
        Some(self.held())
    }

    pub(crate) fn size_error(&mut self, field: SizeField, error: FieldError) {
        if let Some(entry) = &mut self.size {
            entry.error = Some((field, error));
        }
    }

    /// Remember what a piece ending at `to` measures.
    pub(crate) fn show_piece_size(&mut self, placed: &[Point], to: Point) {
        self.live_size = placed.last().map(|last| {
            let length = last.distance(to);
            (
                size_text(length, self.doc().units),
                angle_at(placed, to).map(angle_text).unwrap_or_default(),
            )
        });
    }

    pub(crate) fn show_box_size(&mut self, b: Rect) {
        let units = self.doc().units;
        self.live_size = Some((size_text(b.width(), units), size_text(b.height(), units)));
    }
}

/// An angle for an empty field; what rounds up to a full turn is 0°.
fn angle_text(degrees: f64) -> String {
    let tenths = (degrees * 10.0).round();
    let full_turn = tenths == 0.0 || tenths == 3600.0;
    format_degrees(if full_turn { 0.0 } else { degrees })
}

/// A length for an empty field; nothing until there is one.
fn size_text(mm: f64, units: UnitSystem) -> String {
    if mm > NO_DIRECTION {
        format_length(mm, units)
    } else {
        String::new()
    }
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
    if held == Held::NONE {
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

/// Typing while drawing, through the editor.
#[cfg(test)]
mod typing_tests {
    use super::*;
    use crate::state::{EditorState, Mode};
    use crate::test_util::{NO, SHIFT, click, doc_with, plant_at, state_with};
    use crate::tools::{DrawTarget, Input, Key, LineTarget, ToolKind};
    use loma_core::model::{AreaType, ObjectKind};
    use loma_core::units::{UnitSystem, format_area};

    const BED: DrawTarget = DrawTarget::Area(AreaType::Bed);

    fn p(x: f64, y: f64) -> Point {
        Point::new(x, y)
    }

    /// An editor with `tool` and its first point clicked at the origin.
    fn started(tool: ToolKind) -> EditorState {
        let mut s = state_with(vec![]);
        s.set_tool(tool);
        click(&mut s, Point::ZERO, NO);
        s
    }

    fn bed() -> EditorState {
        started(ToolKind::Polygon(BED))
    }

    fn path() -> EditorState {
        started(ToolKind::Polyline(LineTarget::Path { width: 900. }))
    }

    fn move_to(s: &mut EditorState, x: f64, y: f64) {
        s.handle(Input::Move(p(x, y), NO), 1);
    }

    /// Type a size and press Enter.
    fn enter(s: &mut EditorState, first: &str, second: &str) {
        s.open_size(first);
        s.type_size(SizeField::Second, second);
        s.place_size(1);
    }

    fn finish(s: &mut EditorState) {
        s.handle(Input::Key(Key::Enter, NO), 1);
    }

    fn vertices(s: &EditorState, i: usize) -> Vec<Point> {
        match &s.doc().objects[i].kind {
            ObjectKind::Area { shape, .. } | ObjectKind::Path { shape, .. } => shape.vertices(),
            other => panic!("{other:?}"),
        }
    }

    #[track_caller]
    fn near(got: &[Point], want: &[Point]) {
        let same =
            got.len() == want.len() && got.iter().zip(want).all(|(a, b)| a.distance(*b) < 1e-6);
        assert!(same, "{got:?}, not {want:?}");
    }

    #[track_caller]
    fn error(s: &EditorState, field: SizeField, error: FieldError) {
        assert_eq!(s.size_entry().unwrap().error, Some((field, error)));
    }

    #[test]
    fn enter_places_the_next_point_at_the_typed_length() {
        let mut s = path();
        move_to(&mut s, 500., 0.);
        s.open_size("3.5");
        assert_eq!(s.preview().dims[0].1, "3.50 m");
        s.place_size(1);
        assert_eq!(s.points_placed(), 2);
        assert!(s.size_entry().is_none());
        finish(&mut s);
        near(&vertices(&s, 0), &[p(0., 0.), p(3500., 0.)]);
    }

    #[test]
    fn typed_lengths_beat_the_grid_and_other_objects() {
        let mut s = state_with(vec![plant_at(1300., 0., 600.)]);
        s.set_tool(ToolKind::Polyline(LineTarget::Path { width: 900. }));
        click(&mut s, Point::ZERO, NO);
        move_to(&mut s, 1290., 0.);
        assert!(s.preview().snap.is_some());
        s.open_size("1.234");
        // nothing on the plan claims the point is somewhere else
        assert!(s.preview().snap.is_none() && s.preview().guides.is_empty());
        s.place_size(1);
        finish(&mut s);
        near(&vertices(&s, 1), &[p(0., 0.), p(1234., 0.)]);
    }

    #[test]
    fn units_are_the_ones_the_properties_accept() {
        for (text, mm) in [("350cm", 3500.), ("3,5", 3500.), ("11' 6\"", 3505.2)] {
            let mut s = path();
            move_to(&mut s, 500., 0.);
            enter(&mut s, text, "");
            finish(&mut s);
            near(&vertices(&s, 0), &[p(0., 0.), p(mm, 0.)]);
        }
        let mut s = path();
        s.set_units(UnitSystem::Imperial, 1);
        enter(&mut s, "2", "");
        finish(&mut s);
        near(&vertices(&s, 0), &[p(0., 0.), p(609.6, 0.)]);
    }

    #[test]
    fn a_wrong_entry_keeps_the_box_open_and_says_why() {
        let mut s = bed();
        move_to(&mut s, 500., 0.);
        s.open_size("abc");
        assert_eq!(s.size_entry().unwrap().error, None); // not while typing
        s.place_size(1);
        error(&s, SizeField::First, FieldError::NotALength);
        s.type_size(SizeField::First, "0");
        assert_eq!(s.size_entry().unwrap().error, None);
        s.place_size(1);
        error(&s, SizeField::First, FieldError::MustBePositive);
        s.type_size(SizeField::First, "3");
        s.type_size(SizeField::Second, "x");
        s.place_size(1);
        error(&s, SizeField::Second, FieldError::NotAnAngle);
        // a click doesn't guess either
        click(&mut s, p(5000., 0.), NO);
        error(&s, SizeField::Second, FieldError::NotAnAngle);
        assert_eq!(s.points_placed(), 1);
    }

    #[test]
    fn the_value_holds_while_the_pointer_moves_and_clearing_it_lets_go() {
        let mut s = bed();
        move_to(&mut s, 500., 0.);
        s.open_size("3");
        for (x, y) in [(5000., 0.), (300., 4000.)] {
            move_to(&mut s, x, y);
            assert_eq!(s.preview().dims[0].1, "3.00 m");
        }
        s.type_size(SizeField::First, "");
        assert_eq!(s.preview().dims[0].1, "4.01 m");
        // what the pointer gives shows in the empty fields
        assert_eq!(s.live_size().unwrap().0, "4.01 m");
    }

    #[test]
    fn shift_still_keeps_to_steps_of_15_degrees() {
        let mut s = path();
        s.handle(Input::Move(p(5000., 300.), SHIFT), 1);
        enter(&mut s, "3", "");
        finish(&mut s);
        near(&vertices(&s, 0), &[p(0., 0.), p(3000., 0.)]);
    }

    #[test]
    fn closing_the_box_keeps_the_drawing() {
        let mut s = bed();
        s.open_size("3");
        s.close_size();
        assert!(s.size_entry().is_none());
        assert_eq!(s.points_placed(), 1);
        // Enter on an empty box only closes it
        enter(&mut s, "", "");
        assert!(s.size_entry().is_none());
        assert_eq!(s.points_placed(), 1);
    }

    #[test]
    fn a_click_places_the_typed_size() {
        let mut s = path();
        s.open_size("3");
        click(&mut s, p(8000., 0.), NO);
        assert!(s.size_entry().is_none());
        finish(&mut s);
        near(&vertices(&s, 0), &[p(0., 0.), p(3000., 0.)]);
    }

    #[test]
    fn a_double_click_with_a_size_typed_adds_one_point() {
        let mut s = path();
        s.open_size("3");
        click(&mut s, p(5000., 0.), NO);
        click(&mut s, p(5000., 0.), NO);
        s.handle(Input::DoubleClick(p(5000., 0.), NO), 1);
        near(&vertices(&s, 0), &[p(0., 0.), p(3000., 0.)]);
    }

    #[test]
    fn a_later_click_in_the_same_spot_counts() {
        let mut s = path();
        s.open_size("3");
        click(&mut s, p(5000., 0.), NO);
        s.handle(Input::Down(p(5000., 0.), NO), 2000);
        s.handle(Input::Up(p(5000., 0.), NO), 2000);
        assert_eq!(s.points_placed(), 3);
    }

    #[test]
    fn finish_places_the_typed_piece_first() {
        let mut s = path();
        s.open_size("3");
        finish(&mut s);
        near(&vertices(&s, 0), &[p(0., 0.), p(3000., 0.)]);
    }

    #[test]
    fn finish_with_a_wrong_entry_does_not_finish() {
        let mut s = path();
        click(&mut s, p(2000., 0.), NO);
        s.open_size("abc");
        finish(&mut s);
        assert!(s.doc().objects.is_empty());
        error(&s, SizeField::First, FieldError::NotALength);
    }

    #[test]
    fn switching_tools_finishes_and_never_loses_the_line() {
        for (typed, end) in [("abc", 2000.), ("1", 3000.)] {
            let mut s = path();
            click(&mut s, p(2000., 0.), NO);
            s.open_size(typed);
            s.switch_tool(ToolKind::Select, 1);
            assert!(s.size_entry().is_none());
            assert_eq!(vertices(&s, 0).last().unwrap().x, end, "{typed}");
        }
    }

    #[test]
    fn a_shape_can_be_made_by_typing_only() {
        let mut s = bed();
        enter(&mut s, "4", "");
        enter(&mut s, "3", "90");
        enter(&mut s, "4", "90");
        assert_eq!(
            s.preview().dims.last().unwrap().1,
            format_area(12e6, UnitSystem::Metric)
        );
        finish(&mut s);
        near(
            &vertices(&s, 0),
            &[p(0., 0.), p(4000., 0.), p(4000., 3000.), p(0., 3000.)],
        );
    }

    #[test]
    fn a_typed_wall_loop_closes_on_its_first_corner() {
        let mut s = started(ToolKind::Polyline(LineTarget::Wall {
            thickness: 300.,
            height: 2500.,
        }));
        for (length, angle) in [("4", ""), ("3", "90"), ("4", "90"), ("3", "90")] {
            enter(&mut s, length, angle);
        }
        assert_eq!(s.doc().objects.len(), 5, "four walls and their room");
        assert_eq!(s.tool(), &ToolKind::Select);
        let ends: Vec<_> = s
            .doc()
            .objects
            .iter()
            .filter_map(|o| match &o.kind {
                ObjectKind::Wall { start, end, .. } => Some((*start, *end)),
                _ => None,
            })
            .collect();
        for i in 0..4 {
            assert!(ends[i].1.distance(ends[(i + 1) % 4].0) < 1e-6);
        }
    }

    #[test]
    fn a_dimension_is_typed() {
        let mut s = started(ToolKind::Dimension);
        enter(&mut s, "2", "90");
        let ObjectKind::Dimension { from, to, .. } = s.doc().objects[0].kind else {
            panic!()
        };
        near(&[from, to], &[p(0., 0.), p(0., -2000.)]);
    }

    #[test]
    fn a_box_takes_width_and_depth() {
        let mut s = started(ToolKind::Rect(BED));
        move_to(&mut s, -500., 700.);
        enter(&mut s, "3", "2");
        let ObjectKind::Area { shape, .. } = &s.doc().objects[0].kind else {
            panic!()
        };
        assert_eq!(shape.bounding_box(), Rect::new(-3000., 0., 0., 2000.));
        // an oval with two different sides isn't a circle, whatever Shift says
        let mut s = started(ToolKind::Ellipse(BED));
        s.handle(Input::Move(p(500., 700.), SHIFT), 1);
        enter(&mut s, "3", "2");
        let ObjectKind::Area { shape, .. } = &s.doc().objects[0].kind else {
            panic!()
        };
        assert_eq!(shape.bounding_box().size(), kurbo::Size::new(3000., 2000.));
    }

    #[test]
    fn a_box_needs_both_sides() {
        let mut s = started(ToolKind::Rect(BED));
        enter(&mut s, "3", "");
        error(&s, SizeField::Second, FieldError::NotALength);
        assert!(s.doc().objects.is_empty());
        s.type_size(SizeField::Second, "2");
        s.place_size(1);
        assert_eq!(s.doc().objects.len(), 1);
    }

    #[test]
    fn letting_go_with_the_box_open_keeps_the_shape_going() {
        let mut s = state_with(vec![]);
        s.set_tool(ToolKind::Rect(BED));
        s.handle(Input::Down(Point::ZERO, NO), 1);
        move_to(&mut s, 1000., 1000.);
        s.open_size("3");
        s.handle(Input::Up(p(1000., 1000.), NO), 1);
        assert!(s.doc().objects.is_empty());
        assert!(s.size_entry().is_some());
        s.type_size(SizeField::Second, "2");
        s.place_size(1);
        assert_eq!(s.doc().objects.len(), 1);
    }

    #[test]
    fn tiny_typed_pieces_survive_any_zoom() {
        // 1 px is 20 mm here
        let mut s = path();
        enter(&mut s, "1cm", "");
        enter(&mut s, "2", "");
        finish(&mut s);
        near(&vertices(&s, 0), &[p(0., 0.), p(10., 0.), p(2010., 0.)]);
        let mut s = started(ToolKind::Rect(BED));
        enter(&mut s, "1cm", "2");
        assert_eq!(s.doc().objects.len(), 1);
    }

    #[test]
    fn measure_and_other_tools_take_no_size() {
        let mut s = state_with(vec![]);
        s.set_tool(ToolKind::Polygon(BED));
        assert_eq!(s.size_kind(), None); // before the first click
        s.open_size("3");
        assert!(s.size_entry().is_none());
        for tool in [
            ToolKind::Measure,
            ToolKind::Select,
            ToolKind::Text,
            ToolKind::SetScale,
        ] {
            assert_eq!(started(tool).size_kind(), None);
        }
        assert_eq!(bed().size_kind(), Some(SizeKind::Piece));
        assert_eq!(
            started(ToolKind::Dimension).size_kind(),
            Some(SizeKind::Piece)
        );
        assert_eq!(
            started(ToolKind::Rect(BED)).size_kind(),
            Some(SizeKind::Box)
        );
    }

    #[test]
    fn undo_tools_care_and_opening_a_design_close_the_box() {
        let leave: [fn(&mut EditorState); 6] = [
            |s| {
                s.undo(1);
            },
            |s| s.handle(Input::Key(Key::Backspace, NO), 1),
            |s| s.handle(Input::Key(Key::Escape, NO), 1),
            |s| s.set_tool(ToolKind::Text),
            |s| s.set_mode(Mode::Garden),
            |s| s.open_document(doc_with(vec![])),
        ];
        for (i, leave) in leave.into_iter().enumerate() {
            let mut s = bed();
            s.open_size("3");
            leave(&mut s);
            assert!(s.size_entry().is_none(), "{i}");
            assert!(s.doc().objects.is_empty(), "{i}");
        }
    }

    #[test]
    fn an_angle_without_any_length_asks_for_one() {
        for mut s in [bed(), started(ToolKind::Dimension)] {
            enter(&mut s, "", "90");
            error(&s, SizeField::First, FieldError::NotALength);
            assert_eq!(s.points_placed(), 1);
            assert!(s.doc().objects.is_empty());
        }
    }

    #[test]
    fn a_tap_that_places_a_size_gives_no_direction_to_the_next() {
        let mut s = path();
        s.open_size("3");
        s.type_size(SizeField::Second, "0");
        click(&mut s, p(5000., -1000.), NO);
        // the finger is gone: the next piece turns the usual way, clockwise
        enter(&mut s, "2", "90");
        finish(&mut s);
        near(
            &vertices(&s, 0),
            &[p(0., 0.), p(3000., 0.), p(3000., 2000.)],
        );
    }

    #[test]
    fn undo_point_keeps_showing_the_rest() {
        let mut s = bed();
        enter(&mut s, "4", "");
        enter(&mut s, "3", "90");
        s.undo(1);
        assert_eq!(s.points_placed(), 2);
        assert_eq!(s.preview().shapes.len(), 1);
        s.undo(1);
        s.undo(1);
        assert!(s.preview().shapes.is_empty());
    }

    #[test]
    fn switching_tools_with_only_an_angle_typed_keeps_the_shape() {
        let mut s = bed();
        enter(&mut s, "4", "");
        enter(&mut s, "3", "90");
        s.open_size("");
        s.type_size(SizeField::Second, "90");
        s.switch_tool(ToolKind::Select, 1);
        near(
            &vertices(&s, 0),
            &[p(0., 0.), p(4000., 0.), p(4000., 3000.)],
        );
    }

    #[test]
    fn straight_right_reads_as_0_degrees() {
        // exactly right, and a hair under it, which rounds up to a full turn
        for y in [0., 0.5] {
            let mut s = path();
            s.snap_grid = false;
            s.snap_objects = false;
            move_to(&mut s, 5000., y);
            assert_eq!(s.live_size().unwrap().1, "0°", "{y}");
        }
    }

    #[test]
    fn a_wobbly_first_tap_is_no_direction() {
        let mut s = state_with(vec![]);
        s.set_tool(ToolKind::Rect(BED));
        s.snap_grid = false;
        s.handle(Input::Down(Point::ZERO, NO), 1);
        move_to(&mut s, 0., -50.);
        s.handle(Input::Up(p(0., -50.), NO), 1);
        enter(&mut s, "4", "");
        error(&s, SizeField::Second, FieldError::NotALength);
        s.type_size(SizeField::Second, "3");
        s.place_size(1);
        let ObjectKind::Area { shape, .. } = &s.doc().objects[0].kind else {
            panic!()
        };
        assert_eq!(shape.bounding_box(), Rect::new(0., 0., 4000., 3000.));
    }

    #[test]
    fn switching_units_reads_the_typed_size_again() {
        let mut s = path();
        s.open_size("3");
        assert_eq!(s.preview().dims[0].1, "3.00 m");
        s.set_units(UnitSystem::Imperial, 1);
        assert_eq!(s.preview().dims[0].1, "3' 0\"");
    }
}
