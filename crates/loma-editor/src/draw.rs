//! Drawing tools (rectangle, ellipse, polygon, polyline, plant).

use kurbo::{Rect, Vec2};
use loma_core::command::Command;
use loma_core::geometry::{Point, Shape};
use loma_core::model::{Object, ObjectKind};
use loma_core::query::{SnapKind, snap_angle};
use loma_core::units::{UnitSystem, format_area, format_length};

use crate::house_plan::centroid;
use crate::inspector::FieldError;
use crate::objects::default_name;
use crate::render::outline;
use crate::sizing::{Held, SizeField, held_box, next_point};
use crate::state::{EditorState, Gesture};
use crate::tools::{DrawTarget, Input, Key, LineTarget, Modifiers, Preview, ToolKind};

/// Text height of new labels (mm).
const DEFAULT_LABEL_SIZE: f64 = 300.0;
/// How far a new dimension line sits from what it measures (mm).
const DEFAULT_DIMENSION_OFFSET: f64 = 600.0;
/// From one line of a live size label to the next (px).
const DIM_LINE_PX: f64 = 16.0;

pub(crate) fn handle(s: &mut EditorState, input: Input, now_ms: i64) {
    match s.tool.clone() {
        ToolKind::Rect(_) | ToolKind::Ellipse(_) => drag_shape(s, input, now_ms),
        ToolKind::Polygon(target) => poly(s, input, now_ms, PolyTarget::Closed(target)),
        ToolKind::Polyline(target) => poly(s, input, now_ms, PolyTarget::Open(target)),
        ToolKind::Plant(def) => {
            if let Input::Move(p, m) = input {
                snapped(s, p, m);
            }
            if let Input::Up(p, m) = input {
                let at = snapped(s, p, m);
                let object = def.place(at, s.active_layer_id());
                let id = object.id;
                let index = s.doc().objects.len();
                if s.execute(Command::Insert { object, index }, now_ms) {
                    s.selection = vec![id];
                }
            }
        }
        ToolKind::SetScale => set_scale(s, input),
        ToolKind::Text => {
            if let Input::Move(p, m) = input {
                snapped(s, p, m);
            }
            if let Input::Up(p, m) = input {
                let position = snapped(s, p, m);
                let label = ObjectKind::Label {
                    position,
                    text: crate::strings::EN.new_label.to_string(),
                    size: DEFAULT_LABEL_SIZE,
                };
                insert_new(s, label, now_ms, true);
            }
        }
        ToolKind::Dimension => two_points(s, input, now_ms, true),
        ToolKind::Measure => two_points(s, input, now_ms, false),
        ToolKind::Opening { kind, width } => {
            crate::house_tools::opening_tool(s, input, now_ms, kind, width)
        }
        ToolKind::FillRoom => crate::house_tools::fill_tool(s, input, now_ms),
        ToolKind::Stairs => crate::stairs::stairs_tool(s, input, now_ms),
        ToolKind::Roof => crate::roof_tool::roof_tool(s, input, now_ms),
        ToolKind::Furniture(def) => crate::house_tools::furniture_tool(s, input, now_ms, &def),
        ToolKind::PlaceSensor {
            device,
            name,
            reading,
        } => {
            if let Input::Move(p, m) = input {
                snapped(s, p, m);
            }
            if let Input::Up(p, m) = input {
                let position = snapped(s, p, m);
                let kind = ObjectKind::Sensor {
                    device,
                    reading,
                    position,
                };
                let object = Object::new(name, kind, s.active_layer_id());
                let id = object.id;
                let index = s.doc().objects.len();
                if s.execute(Command::Insert { object, index }, now_ms) {
                    s.selection = vec![id];
                }
                s.cancel_gesture();
                s.tool = ToolKind::Select;
            }
        }
        ToolKind::Select => {}
    }
}

/// Draw the preview again from where the pointer last was and what is typed.
pub(crate) fn refresh(s: &mut EditorState) {
    s.preview.snap = None;
    s.preview.guides.clear();
    match s.gesture.clone() {
        Gesture::Poly { points, .. } => {
            let next = next_corner(s, &points);
            poly_preview(s, &points, next);
        }
        Gesture::TwoPoints { points } if points.len() == 1 => {
            let next = next_corner(s, &points);
            line_preview(s, points[0], next);
        }
        Gesture::DragShape { start, .. } => box_preview(s, start),
        _ => {}
    }
}

/// Place the next point, or the box, at the size typed (already checked).
pub(crate) fn place(s: &mut EditorState, now_ms: i64) {
    match s.gesture.clone() {
        Gesture::Poly { mut points, .. } => {
            let next = next_corner(s, &points);
            if points.last().is_some_and(|last| no_length(s, *last, next)) {
                return;
            }
            s.size = None;
            let target = match s.tool.clone() {
                ToolKind::Polygon(t) => PolyTarget::Closed(t),
                ToolKind::Polyline(t) => PolyTarget::Open(t),
                _ => return,
            };
            // back on the first corner: closed, as when it is clicked
            if points.len() >= 3 && target.closes() && points[0].distance(next) <= SAME_POINT_MM {
                let wall = matches!(target, PolyTarget::Open(LineTarget::Wall { .. }));
                return finish_poly(s, &target, now_ms, wall);
            }
            points.push(next);
            s.gesture = Gesture::Poly {
                points,
                pressed: None,
                typed_click: None,
            };
            refresh(s);
        }
        Gesture::TwoPoints { points } if points.len() == 1 => {
            let to = next_corner(s, &points);
            if !no_length(s, points[0], to) {
                insert_dimension(s, points[0], to, now_ms);
            }
        }
        Gesture::DragShape { start, .. } => place_box(s, start, now_ms),
        _ => {}
    }
}

/// Only an angle is typed and the pointer gives no length: ask for one.
fn no_length(s: &mut EditorState, from: Point, to: Point) -> bool {
    let none = from.distance(to) < 1e-6;
    if none {
        s.size_error(SizeField::First, FieldError::NotALength);
    }
    none
}

/// Where the next point goes: at the typed length and angle, or else where
/// the snapped pointer is.
fn next_corner(s: &mut EditorState, points: &[Point]) -> Point {
    let last = points.last().copied();
    let aim = s.aim.map(|(p, m)| poly_cursor(s, p, m, last));
    let held = s.held();
    if held != Held::NONE {
        // the marks would point at where the pointer is, not the point
        s.preview.snap = None;
        s.preview.guides.clear();
    }
    next_point(points, aim, held)
}

fn insert_dimension(s: &mut EditorState, from: Point, to: Point, now_ms: i64) {
    let dim = ObjectKind::Dimension {
        from,
        to,
        offset: DEFAULT_DIMENSION_OFFSET,
    };
    insert_new(s, dim, now_ms, true);
}

fn line_preview(s: &mut EditorState, a: Point, b: Point) {
    s.show_piece_size(&[a], b);
    s.preview = Preview {
        shapes: vec![crate::render::RenderShape::Line { from: a, to: b }],
        dims: vec![(a.midpoint(b), format_length(a.distance(b), s.doc().units))],
        snap: s.preview.snap,
        marquee: None,
        guides: std::mem::take(&mut s.preview.guides),
    };
}

fn closed_kind(s: &EditorState, target: &DrawTarget, shape: Shape) -> ObjectKind {
    match target {
        DrawTarget::Room(floor) => ObjectKind::Room {
            height: crate::house::default_room_height(&s.view(), s.floor(), &shape),
            shape,
            holes: vec![],
            floor: *floor,
            seed: None,
        },
        DrawTarget::Plot => ObjectKind::PlotBoundary { shape },
        DrawTarget::Area(area_type) => ObjectKind::Area {
            area_type: *area_type,
            shape,
        },
        DrawTarget::Structure(kind) => ObjectKind::Structure {
            kind: *kind,
            footprint: shape,
            height: crate::catalog::structure_height(*kind),
        },
    }
}

/// Add a new object on top, select it and go back to the select tool.
pub(crate) fn insert_new(s: &mut EditorState, kind: ObjectKind, now_ms: i64, back_to_select: bool) {
    if kind.is_house() {
        let name = default_name(&kind);
        if let Some(id) = crate::house_tools::insert_house(s, kind, name, now_ms) {
            s.selection = vec![id];
        }
    } else {
        let object = Object::new(default_name(&kind), kind, s.active_layer_id());
        let id = object.id;
        let index = s.doc().objects.len();
        if s.execute(Command::Insert { object, index }, now_ms) {
            s.selection = vec![id];
        }
    }
    s.cancel_gesture();
    if back_to_select {
        s.tool = ToolKind::Select;
    }
}

pub(crate) fn snapped(s: &mut EditorState, p: Point, m: Modifiers) -> Point {
    let r = s.snap_point(p, m, &[]);
    s.preview.snap = Some(r).filter(|r| r.kind != SnapKind::None);
    s.preview.guides.clear();
    let mut point = r.point;
    // line up with other objects' edges and centres, unless already on a corner/edge
    if s.guides_on(m) && matches!(r.kind, SnapKind::None | SnapKind::Grid) {
        let (others, _) = s.guide_context(&[]);
        let tol = s.viewport.px_to_mm(s.snap_radius_px);
        let (aligned, lines) = crate::guides::point_guides(p, &others, tol);
        for l in &lines {
            if l.from.x == l.to.x {
                point.x = aligned.x; // a vertical guide: x lined up
            } else {
                point.y = aligned.y;
            }
        }
        s.preview.guides = lines;
    }
    point
}

fn box_shape(b: Rect, ellipse: bool, circle: bool) -> Shape {
    if !ellipse {
        Shape::rect(Point::new(b.x0, b.y0), b.width(), b.height())
    } else if circle {
        Shape::circle(b.center(), b.width() / 2.0)
    } else {
        Shape::ellipse(b.center(), b.width() / 2.0, b.height() / 2.0)
    }
}

/// How big the shape drawn so far is, written at its middle.
fn area_label(shape: &Shape, units: UnitSystem) -> Option<(Point, String)> {
    let area = shape.filled_area();
    (area >= 1.0).then(|| {
        let middle = centroid(&shape.flatten(10.0)).unwrap_or(shape.bounding_box().center());
        (middle, format_area(area, units))
    })
}

/// The box that would be placed now, and whether it is a square or circle.
fn current_box(s: &mut EditorState, start: Point) -> Option<(Rect, bool)> {
    let aim = s.aim.map(|(p, m)| snapped(s, p, m));
    let held = s.held();
    if held != Held::NONE {
        s.preview.snap = None;
        s.preview.guides.clear();
    }
    let square = s.aim.is_some_and(|(_, m)| m.shift);
    let b = held_box(start, aim, held.length, held.angle, square)?;
    Some((b, square && (b.width() - b.height()).abs() < 1e-6))
}

/// What the rectangle and oval tools make.
fn box_target(s: &EditorState) -> Option<(DrawTarget, bool)> {
    match &s.tool {
        ToolKind::Rect(t) => Some((t.clone(), false)),
        ToolKind::Ellipse(t) => Some((t.clone(), true)),
        _ => None,
    }
}

/// Which sides of `b` are too small to be meant: thinner than a pixel and not typed.
fn thin_side(s: &EditorState, b: Rect) -> Option<SizeField> {
    let min = s.viewport.px_to_mm(1.0);
    let held = s.held();
    if b.width() < min && held.length.is_none() {
        Some(SizeField::First)
    } else if b.height() < min && held.angle.is_none() {
        Some(SizeField::Second)
    } else {
        None
    }
}

/// Add the box, or say which side is missing.
fn place_box(s: &mut EditorState, start: Point, now_ms: i64) {
    let Some((target, ellipse)) = box_target(s) else {
        return;
    };
    let b = current_box(s, start);
    let missing = match b {
        Some((b, _)) => thin_side(s, b),
        None if s.held().length.is_none() => Some(SizeField::First),
        None => Some(SizeField::Second),
    };
    match (missing, b) {
        (None, Some((b, square))) => {
            let shape = box_shape(b, ellipse, square);
            insert_new(s, closed_kind(s, &target, shape), now_ms, true);
        }
        (missing, _) => {
            s.size_error(missing.unwrap_or(SizeField::First), FieldError::NotALength);
        }
    }
}

/// Show the rectangle or oval that would be placed now.
fn box_preview(s: &mut EditorState, start: Point) {
    let Some((target, ellipse)) = box_target(s) else {
        return;
    };
    let Some((b, square)) = current_box(s, start) else {
        s.live_size = None;
        s.preview = Preview::default();
        return;
    };
    s.show_box_size(b);
    let units = s.doc().units;
    let size = format!(
        "{} × {}",
        format_length(b.width(), units),
        format_length(b.height(), units)
    );
    let mut dims = vec![(b.center(), size)];
    let mut shapes = Vec::new();
    if thin_side(s, b).is_none() {
        let shape = box_shape(b, ellipse, square);
        // on a line of its own under the size
        let below = Vec2::new(0.0, s.viewport.px_to_mm(DIM_LINE_PX));
        dims.extend(area_label(&shape, units).map(|(_, text)| (b.center() + below, text)));
        shapes.push(outline(&closed_kind(s, &target, shape)));
    }
    s.preview = Preview {
        shapes,
        dims,
        snap: s.preview.snap,
        marquee: None,
        guides: std::mem::take(&mut s.preview.guides),
    };
}

/// Rectangles and ovals: drag from corner to corner, or click both corners.
fn drag_shape(s: &mut EditorState, input: Input, now_ms: i64) {
    match input {
        Input::Down(p, m) => {
            if let Gesture::DragShape { pressed, .. } = &mut s.gesture {
                *pressed = Some(p); // the second corner
                return;
            }
            let start = snapped(s, p, m);
            s.gesture = Gesture::DragShape {
                start,
                raw_start: p,
                pressed: Some(p),
                waiting: false,
            };
        }
        Input::Move(p, m) => {
            if let Gesture::DragShape { .. } = s.gesture {
                s.aim = Some((p, m));
                refresh(s);
            } else {
                snapped(s, p, m);
            }
        }
        Input::Up(p, m) => {
            let Gesture::DragShape {
                start,
                raw_start,
                pressed: Some(down),
                waiting,
            } = s.gesture
            else {
                return;
            };
            s.gesture = Gesture::DragShape {
                start,
                raw_start,
                pressed: None,
                waiting: true,
            };
            let Some(held) = s.checked_size() else {
                return;
            };
            let threshold = s.drag_threshold_mm();
            if waiting && held == Held::NONE && raw_start.distance(p) <= threshold {
                s.cancel_gesture(); // the same corner again
                return;
            }
            // A press that barely moved is a click, even if snapping moved the
            // ends apart. Letting go of a drag while a size is being typed
            // leaves the typing to finish the shape.
            if waiting || (down.distance(p) > threshold && s.size.is_none()) {
                s.aim = Some((p, m));
                place_box(s, start, now_ms);
            } else if down.distance(p) <= threshold {
                s.aim = None; // a wobble in the click is no direction
                refresh(s);
            }
        }
        Input::Key(Key::Enter, _) if s.size.is_some() => s.place_size(now_ms),
        Input::Key(Key::Escape, _) => s.cancel_gesture(),
        Input::DoubleClick(..) | Input::Key(..) => {}
    }
}

/// Set-scale tool: click two points on the photo (no snapping — you click on
/// what the photo shows), then type the real distance in the hint bar.
fn set_scale(s: &mut EditorState, input: Input) {
    if s.doc().background.is_none() {
        return;
    }
    let mut points = match &s.gesture {
        Gesture::Scale { points } => points.clone(),
        _ => Vec::new(),
    };
    match input {
        Input::Up(p, _) if points.len() < 2 => {
            let min = s.viewport.px_to_mm(1.0);
            if points.last().is_none_or(|last| last.distance(p) > min) {
                points.push(p);
            }
        }
        Input::Move(p, _) if points.len() == 1 => {
            let a = points[0];
            let units = s.doc().units;
            s.preview = Preview {
                shapes: vec![crate::render::RenderShape::Line { from: a, to: p }],
                dims: vec![(a.midpoint(p), format_length(a.distance(p), units))],
                ..Preview::default()
            };
            return;
        }
        Input::Key(Key::Escape, _) => {
            s.cancel_gesture();
            return;
        }
        _ => return,
    }
    if points.len() == 2 {
        let (a, b) = (points[0], points[1]);
        s.preview = Preview {
            shapes: vec![crate::render::RenderShape::Line { from: a, to: b }],
            dims: vec![(a.midpoint(b), format_length(a.distance(b), s.doc().units))],
            ..Preview::default()
        };
    }
    s.gesture = Gesture::Scale { points };
}

/// Dimension tool (`store`) and measure tool: two snapped clicks. A dimension
/// is added after the second; a measurement stays on screen until the next click.
fn two_points(s: &mut EditorState, input: Input, now_ms: i64, store: bool) {
    let mut points = match &s.gesture {
        Gesture::TwoPoints { points } => points.clone(),
        _ => Vec::new(),
    };
    match input {
        Input::Move(p, m) => {
            if points.len() == 2 {
                return; // keep showing the finished measurement
            }
            if points.is_empty() {
                snapped(s, p, m);
            } else {
                s.aim = Some((p, m));
                refresh(s);
            }
        }
        Input::Up(p, m) => {
            if points.len() == 2 {
                points.clear();
                s.preview = Preview::default();
            }
            let Some(held) = s.checked_size() else {
                return;
            };
            if held != Held::NONE {
                s.aim = Some((p, m));
                return place(s, now_ms);
            }
            let at = snapped(s, p, m);
            let min = s.viewport.px_to_mm(1.0);
            if points.last().is_some_and(|last| last.distance(at) <= min) {
                return;
            }
            s.aim = None;
            s.size = None;
            points.push(at);
            if let [a, b] = points[..] {
                if store {
                    return insert_dimension(s, a, b, now_ms);
                }
                line_preview(s, a, b);
            }
            s.gesture = Gesture::TwoPoints { points };
        }
        Input::Key(Key::Enter, _) if s.size.is_some() => s.place_size(now_ms),
        Input::Key(Key::Escape, _) => s.cancel_gesture(),
        _ => {}
    }
}

enum PolyTarget {
    Closed(DrawTarget),
    Open(LineTarget),
}

impl PolyTarget {
    /// Clicking the first point again closes it.
    fn closes(&self) -> bool {
        matches!(
            self,
            PolyTarget::Closed(_) | PolyTarget::Open(LineTarget::Wall { .. })
        )
    }
}

/// Points this close (mm) are the same one.
const SAME_POINT_MM: f64 = 1.0;
/// The second click of a double-click comes within this time.
const DOUBLE_CLICK_MS: i64 = 500;

/// Angle step used when Shift is held while drawing lines.
const ANGLE_STEP: f64 = std::f64::consts::PI / 12.0;

fn poly_cursor(s: &mut EditorState, p: Point, m: Modifiers, last: Option<Point>) -> Point {
    match last {
        Some(last) if m.shift && matches!(s.gesture, Gesture::Poly { .. }) => {
            s.preview.snap = None;
            s.preview.guides.clear(); // the angle decides the point, not alignment
            snap_angle(last, p, ANGLE_STEP)
        }
        _ => snapped(s, p, m),
    }
}

fn poly_points(s: &EditorState) -> Vec<Point> {
    match &s.gesture {
        Gesture::Poly { points, .. } => points.clone(),
        _ => Vec::new(),
    }
}

fn poly_preview(s: &mut EditorState, points: &[Point], cursor: Point) {
    s.show_piece_size(points, cursor);
    let closed = matches!(s.tool, ToolKind::Polygon(_));
    let mut all = points.to_vec();
    all.push(cursor);
    let shapes = if all.len() >= 2 {
        let shape = Shape::polyline(&all, false);
        vec![crate::render::RenderShape::Path {
            d: shape.to_bez_path().to_svg(),
            closed: false,
        }]
    } else {
        Vec::new()
    };
    let mut dims: Vec<_> = points
        .last()
        .map(|last| {
            (
                last.midpoint(cursor),
                format_length(last.distance(cursor), s.doc().units),
            )
        })
        .into_iter()
        .collect();
    if closed && all.len() >= 3 {
        dims.extend(area_label(&Shape::polyline(&all, true), s.doc().units));
    }
    let snap = s.preview.snap;
    let guides = std::mem::take(&mut s.preview.guides);
    s.preview = Preview {
        shapes,
        dims,
        snap,
        marquee: None,
        guides,
    };
}

fn finish_poly(s: &mut EditorState, target: &PolyTarget, now_ms: i64, close_wall: bool) {
    let merge = SAME_POINT_MM;
    let mut points: Vec<Point> = Vec::new();
    for p in poly_points(s) {
        if points.last().is_none_or(|last| last.distance(p) > merge) {
            points.push(p);
        }
    }
    let closed = matches!(target, PolyTarget::Closed(_)) || close_wall;
    if closed && points.len() > 1 && points[0].distance(points[points.len() - 1]) <= merge {
        points.pop();
    }
    let needed = if closed { 3 } else { 2 };
    if points.len() < needed {
        s.cancel_gesture();
        return;
    }
    let kind = match target {
        PolyTarget::Closed(t) => closed_kind(s, t, Shape::polyline(&points, true)),
        PolyTarget::Open(LineTarget::Path { width }) => ObjectKind::Path {
            shape: Shape::polyline(&points, false),
            width: *width,
        },
        PolyTarget::Open(LineTarget::Linear {
            kind,
            thickness,
            height,
        }) => ObjectKind::Linear {
            kind: *kind,
            shape: Shape::polyline(&points, false),
            thickness: *thickness,
            height: *height,
        },
        PolyTarget::Open(LineTarget::Wall { thickness, height }) => {
            let (thickness, height) = (*thickness, *height);
            crate::house_tools::insert_walls(s, &points, close_wall, thickness, height, now_ms);
            s.cancel_gesture();
            s.tool = ToolKind::Select;
            return;
        }
    };
    insert_new(s, kind, now_ms, true);
}

fn poly(s: &mut EditorState, input: Input, now_ms: i64, target: PolyTarget) {
    match input {
        Input::Down(p, _) => match &mut s.gesture {
            Gesture::Poly { pressed, .. } => *pressed = Some(p),
            _ => {
                s.gesture = Gesture::Poly {
                    points: Vec::new(),
                    pressed: Some(p),
                    typed_click: None,
                }
            }
        },
        Input::Move(p, m) => {
            if matches!(s.gesture, Gesture::Poly { .. }) {
                s.aim = Some((p, m));
                refresh(s);
            } else {
                snapped(s, p, m); // show the snap indicator before the first click
            }
        }
        Input::Up(p, m) => {
            let threshold = s.drag_threshold_mm();
            let close_radius = s.viewport.px_to_mm(s.snap_radius_px);
            let Gesture::Poly {
                points,
                pressed: Some(down),
                typed_click,
            } = s.gesture.clone()
            else {
                return;
            };
            s.gesture = Gesture::Poly {
                points: points.clone(),
                pressed: None,
                typed_click: None,
            };
            if down.distance(p) > threshold {
                return; // a drag, not a click: ignore it
            }
            if typed_click.is_some_and(|(at, then)| {
                at.distance(p) <= threshold && now_ms - then < DOUBLE_CLICK_MS
            }) {
                return; // the second click of a double-click
            }
            let Some(held) = s.checked_size() else {
                return;
            };
            if held != Held::NONE {
                s.aim = Some((p, m));
                place(s, now_ms);
                if s.size.is_none()
                    && let Gesture::Poly { typed_click, .. } = &mut s.gesture
                {
                    *typed_click = Some((p, now_ms));
                    s.aim = None; // a finger is gone after a tap
                    refresh(s);
                }
                return;
            }
            s.size = None;
            s.aim = None;
            let cursor = poly_cursor(s, p, m, points.last().copied());
            if target.closes()
                && points.len() >= 3
                // the click itself counts, even if alignment pulled the cursor away
                && (points[0].distance(p) <= close_radius
                    || points[0].distance(cursor) <= close_radius)
            {
                let wall = matches!(target, PolyTarget::Open(LineTarget::Wall { .. }));
                finish_poly(s, &target, now_ms, wall);
                return;
            }
            let mut points = points;
            // the same place again (a double-click) adds nothing
            let same = s.viewport.px_to_mm(1.0);
            if points
                .last()
                .is_none_or(|last| last.distance(cursor) > same)
            {
                points.push(cursor);
            }
            poly_preview(s, &points, cursor);
            s.gesture = Gesture::Poly {
                points,
                pressed: None,
                typed_click: None,
            };
        }
        Input::DoubleClick(..) | Input::Key(Key::Enter, _) => {
            if s.size.is_some() {
                s.place_size(now_ms);
                // still open: something is wrong with it
                if s.size.is_some() || !matches!(s.gesture, Gesture::Poly { .. }) {
                    return;
                }
            }
            finish_poly(s, &target, now_ms, false)
        }
        Input::Key(Key::Backspace | Key::Delete, _) => {
            s.size = None;
            if let Gesture::Poly { points, .. } = &mut s.gesture {
                points.pop();
                let points = points.clone();
                if let Some(&last) = points.last() {
                    poly_preview(s, &points[..points.len() - 1], last);
                } else {
                    s.preview = Preview::default();
                }
            }
        }
        Input::Key(Key::Escape, _) => s.cancel_gesture(),
    }
}

#[cfg(test)]
mod tests {
    use crate::catalog::builtin_plants;
    use crate::state::EditorState;
    use crate::test_util::{NO, SHIFT, click, plant_at, state_with};
    use crate::tools::{DrawTarget, Input, Key, LineTarget, ToolKind};
    use kurbo::Rect;
    use loma_core::geometry::{Point, PrimitiveHint};
    use loma_core::model::{AreaType, LinearKind, ObjectKind};
    use loma_core::units::{UnitSystem, format_area};

    #[test]
    fn rect_tool_draws_bed_with_live_dims() {
        let mut s = state_with(vec![]);
        s.set_tool(ToolKind::Rect(DrawTarget::Area(AreaType::Bed)));
        s.handle(Input::Down(Point::new(1000., 1000.), NO), 1);
        s.handle(Input::Move(Point::new(5000., 4000.), NO), 1);
        assert_eq!(s.preview().dims[0].1, "4.00 m × 3.00 m");
        s.handle(Input::Up(Point::new(5000., 4000.), NO), 2);
        let o = &s.doc().objects[0];
        assert!(
            matches!(&o.kind, ObjectKind::Area { area_type: AreaType::Bed, shape } if (shape.area() - 12e6).abs() < 1.0)
        );
        assert_eq!(s.selection, vec![o.id]);
        assert_eq!(s.tool(), &ToolKind::Select);
        assert_eq!(o.name, "Bed");
    }

    #[test]
    fn rect_tool_normalises_and_squares_with_shift() {
        let mut s = state_with(vec![]);
        s.set_tool(ToolKind::Rect(DrawTarget::Plot));
        s.handle(Input::Down(Point::new(5000., 4000.), SHIFT), 1);
        s.handle(Input::Up(Point::new(1000., 3000.), SHIFT), 1);
        let ObjectKind::PlotBoundary { shape } = &s.doc().objects[0].kind else {
            panic!()
        };
        assert_eq!(
            shape.bounding_box(),
            kurbo::Rect::new(1000., 0., 5000., 4000.)
        );
    }

    #[test]
    fn click_without_drag_creates_nothing() {
        let mut s = state_with(vec![]);
        s.set_tool(ToolKind::Rect(DrawTarget::Area(AreaType::Lawn)));
        click(&mut s, Point::new(1000., 1000.), NO);
        assert!(s.doc().objects.is_empty());
        s.set_tool(ToolKind::Ellipse(DrawTarget::Area(AreaType::Lawn)));
        click(&mut s, Point::new(1000., 1000.), NO);
        assert!(s.doc().objects.is_empty());
    }

    #[test]
    fn escape_cancels_drag() {
        let mut s = state_with(vec![]);
        s.set_tool(ToolKind::Rect(DrawTarget::Area(AreaType::Lawn)));
        s.handle(Input::Down(Point::new(0., 0.), NO), 1);
        s.handle(Input::Key(Key::Escape, NO), 1);
        s.handle(Input::Up(Point::new(3000., 3000.), NO), 1);
        assert!(s.doc().objects.is_empty());
        assert!(s.preview().shapes.is_empty());
    }

    #[test]
    fn ellipse_and_circle() {
        let mut s = state_with(vec![]);
        s.set_tool(ToolKind::Ellipse(DrawTarget::Area(AreaType::Water)));
        s.handle(Input::Down(Point::ZERO, NO), 1);
        s.handle(Input::Up(Point::new(4000., 2000.), NO), 1);
        assert!(
            matches!(&s.doc().objects[0].kind, ObjectKind::Area { shape, .. }
            if shape.hint == Some(PrimitiveHint::Ellipse { rx: 2000., ry: 1000., rotation: 0. }))
        );
        s.set_tool(ToolKind::Ellipse(DrawTarget::Area(AreaType::Lawn)));
        s.handle(Input::Down(Point::ZERO, SHIFT), 2);
        s.handle(Input::Up(Point::new(4000., 2000.), SHIFT), 2);
        let ObjectKind::Area { shape, .. } = &s.doc().objects[1].kind else {
            panic!()
        };
        assert_eq!(shape.hint, Some(PrimitiveHint::Circle { radius: 2000. }));
        assert_eq!(shape.bounding_box().center(), Point::new(2000., 2000.));
    }

    #[test]
    fn polygon_closes_on_first_vertex() {
        let mut s = state_with(vec![]);
        s.set_tool(ToolKind::Polygon(DrawTarget::Plot));
        for p in [(0., 0.), (10_000., 0.), (10_000., 8000.)] {
            click(&mut s, Point::new(p.0, p.1), NO);
        }
        click(&mut s, Point::new(40., 30.), NO);
        let ObjectKind::PlotBoundary { shape } = &s.doc().objects[0].kind else {
            panic!()
        };
        assert!(shape.closed);
        assert_eq!(shape.vertices().len(), 3);
        assert_eq!(s.tool(), &ToolKind::Select);
    }

    #[test]
    fn too_few_points_cancels() {
        let mut s = state_with(vec![]);
        s.set_tool(ToolKind::Polygon(DrawTarget::Area(AreaType::Bed)));
        click(&mut s, Point::new(0., 0.), NO);
        click(&mut s, Point::new(3000., 0.), NO);
        s.handle(Input::Key(Key::Enter, NO), 1);
        assert!(s.doc().objects.is_empty());
    }

    #[test]
    fn double_click_finishes_path_without_duplicate_vertex() {
        let mut s = state_with(vec![]);
        s.set_tool(ToolKind::Polyline(LineTarget::Path { width: 900. }));
        click(&mut s, Point::new(0., 0.), NO);
        click(&mut s, Point::new(5000., 0.), NO);
        click(&mut s, Point::new(5000., 0.), NO);
        s.handle(Input::DoubleClick(Point::new(5000., 0.), NO), 1);
        let ObjectKind::Path { shape, width } = &s.doc().objects[0].kind else {
            panic!()
        };
        assert_eq!(*width, 900.);
        assert_eq!(
            shape.vertices(),
            vec![Point::new(0., 0.), Point::new(5000., 0.)]
        );
        assert!(!shape.closed);
    }

    #[test]
    fn rubber_band_shows_length_and_shift_snaps_angle() {
        let mut s = state_with(vec![]);
        s.set_tool(ToolKind::Polyline(LineTarget::Linear {
            kind: LinearKind::Fence,
            thickness: 50.,
            height: 1800.,
        }));
        click(&mut s, Point::new(0., 0.), NO);
        s.handle(Input::Move(Point::new(3000., 0.), NO), 1);
        assert_eq!(s.preview().dims[0].1, "3.00 m");
        s.handle(Input::Move(Point::new(5000., 300.), SHIFT), 1);
        assert_eq!(s.preview().dims[0].1, "5.01 m");
        click(&mut s, Point::new(5000., 300.), SHIFT);
        s.handle(Input::Key(Key::Enter, NO), 1);
        let ObjectKind::Linear { shape, .. } = &s.doc().objects[0].kind else {
            panic!()
        };
        assert!(shape.vertices()[1].y.abs() < 1e-9);
    }

    #[test]
    fn backspace_removes_last_vertex_and_escape_cancels() {
        let mut s = state_with(vec![plant_at(9000., 9000., 600.)]);
        s.selection = vec![s.doc().objects[0].id];
        s.set_tool(ToolKind::Polygon(DrawTarget::Area(AreaType::Bed)));
        for p in [(0., 0.), (3000., 0.), (3000., 3000.), (6000., 6000.)] {
            click(&mut s, Point::new(p.0, p.1), NO);
        }
        s.handle(Input::Key(Key::Backspace, NO), 1);
        s.handle(Input::Key(Key::Enter, NO), 1);
        assert_eq!(s.doc().objects.len(), 2); // plant not deleted; bed has 3 vertices
        let ObjectKind::Area { shape, .. } = &s.doc().objects[1].kind else {
            panic!()
        };
        assert_eq!(shape.vertices().len(), 3);
        s.set_tool(ToolKind::Polygon(DrawTarget::Area(AreaType::Bed)));
        click(&mut s, Point::new(0., 0.), NO);
        s.handle(Input::Key(Key::Escape, NO), 1);
        assert!(s.preview().shapes.is_empty());
        assert_eq!(s.doc().objects.len(), 2);
    }

    #[test]
    fn plant_tool_places_copies_and_stays_active() {
        let mut s = state_with(vec![]);
        let def = builtin_plants()
            .into_iter()
            .find(|p| p.id == "lavender")
            .unwrap();
        s.set_tool(ToolKind::Plant(def));
        click(&mut s, Point::new(1210., 1290.), NO);
        click(&mut s, Point::new(3000., 3000.), NO);
        assert_eq!(s.doc().objects.len(), 2);
        assert!(matches!(s.tool(), ToolKind::Plant(_)));
        assert!(
            matches!(&s.doc().objects[0].kind, ObjectKind::Plant { position, spread, catalog_id, .. }
            if *position == Point::new(1200., 1300.) && *spread == 600. && catalog_id.as_deref() == Some("lavender"))
        );
    }

    #[test]
    fn undo_while_drawing_removes_last_vertex_only() {
        let mut s = state_with(vec![plant_at(9000., 9000., 600.)]);
        s.set_tool(ToolKind::Polygon(DrawTarget::Area(AreaType::Bed)));
        for p in [(0., 0.), (3000., 0.), (3000., 3000.), (6000., 6000.)] {
            click(&mut s, Point::new(p.0, p.1), NO);
        }
        assert!(s.undo(1));
        assert_eq!(s.doc().objects.len(), 1); // the plant is still there
        s.handle(Input::Key(Key::Enter, NO), 1);
        let ObjectKind::Area { shape, .. } = &s.doc().objects[1].kind else {
            panic!()
        };
        assert_eq!(shape.vertices().len(), 3);
    }

    #[test]
    fn jittery_click_with_rect_tool_creates_nothing() {
        let mut s = state_with(vec![]);
        s.set_tool(ToolKind::Rect(DrawTarget::Area(AreaType::Bed)));
        // ~1.4 px of travel that crosses a grid midpoint
        s.handle(Input::Down(Point::new(1040., 1040.), NO), 1);
        s.handle(Input::Up(Point::new(1060., 1060.), NO), 1);
        assert!(s.doc().objects.is_empty());
    }

    #[test]
    fn switching_tool_finishes_a_line_in_progress() {
        let mut s = state_with(vec![]);
        s.set_tool(ToolKind::Polyline(LineTarget::Path { width: 900. }));
        click(&mut s, Point::new(0., 0.), NO);
        click(&mut s, Point::new(5000., 0.), NO);
        assert_eq!(s.points_placed(), 2);
        s.switch_tool(ToolKind::Select, 1);
        assert_eq!(s.doc().objects.len(), 1);
        assert_eq!(s.tool(), &ToolKind::Select);
        assert_eq!(s.points_placed(), 0);
    }

    #[test]
    fn switching_tool_drops_a_shape_that_cannot_be_finished() {
        let mut s = state_with(vec![]);
        s.set_tool(ToolKind::Polygon(DrawTarget::Area(AreaType::Bed)));
        click(&mut s, Point::new(0., 0.), NO);
        click(&mut s, Point::new(3000., 0.), NO);
        s.switch_tool(ToolKind::Select, 1);
        assert!(s.doc().objects.is_empty());
        assert_eq!(s.tool(), &ToolKind::Select);
    }

    fn photo() -> loma_core::model::BackgroundImage {
        loma_core::model::BackgroundImage {
            image_ref: "k".into(),
            mime: "image/png".into(),
            width_px: 1000,
            height_px: 800,
            origin: Point::ZERO,
            mm_per_px: 10.,
            rotation: 0.,
            opacity: 0.5,
            locked: true,
        }
    }

    #[test]
    fn set_scale_tool_measures_two_points_and_applies() {
        let mut s = state_with(vec![]);
        s.set_background(Some(photo()), 1);
        s.set_tool(ToolKind::SetScale);
        click(&mut s, Point::new(1000., 1000.), NO);
        click(&mut s, Point::new(4000., 5000.), NO); // 5000 mm on screen
        let (a, b, len) = s.pending_scale().unwrap();
        assert_eq!((a, b), (Point::new(100., 100.), Point::new(400., 500.)));
        assert!((len - 5000.).abs() < 1e-9);
        assert_eq!(
            s.apply_scale("abc", 2),
            Err(crate::state::ScaleError::NotALength)
        );
        s.apply_scale("10 m", 3).unwrap();
        let bg = s.doc().background.clone().unwrap();
        assert!((bg.mm_per_px - 20.).abs() < 1e-9);
        assert!((bg.px_to_world(Point::new(100., 100.)) - Point::new(1000., 1000.)).hypot() < 1e-6);
        assert_eq!(s.tool(), &ToolKind::Select);
        assert!(s.undo(4));
        assert!((s.doc().background.clone().unwrap().mm_per_px - 10.).abs() < 1e-9);
    }

    #[test]
    fn set_scale_needs_a_photo_and_two_distinct_points() {
        let mut s = state_with(vec![]);
        s.set_tool(ToolKind::SetScale);
        click(&mut s, Point::new(0., 0.), NO);
        click(&mut s, Point::new(1000., 0.), NO);
        assert!(s.pending_scale().is_none());
        assert_eq!(
            s.apply_scale("1 m", 1),
            Err(crate::state::ScaleError::NoBackground)
        );
        s.set_background(Some(photo()), 2);
        s.set_tool(ToolKind::SetScale);
        click(&mut s, Point::new(500., 500.), NO);
        click(&mut s, Point::new(500., 500.), NO); // same spot is ignored
        assert!(s.pending_scale().is_none());
        assert_eq!(s.points_placed(), 1);
    }

    #[test]
    fn text_tool_places_a_label() {
        let mut s = state_with(vec![]);
        s.set_tool(ToolKind::Text);
        click(&mut s, Point::new(1000., 1000.), NO);
        assert!(
            matches!(&s.doc().objects[0].kind, ObjectKind::Label { text, size, .. } if text == crate::strings::EN.new_label && *size == 300.)
        );
        assert_eq!(s.tool(), &ToolKind::Select);
        assert_eq!(s.selection.len(), 1);
    }

    #[test]
    fn dimension_tool_needs_two_points() {
        let mut s = state_with(vec![]);
        s.set_tool(ToolKind::Dimension);
        click(&mut s, Point::new(0., 0.), NO);
        assert!(s.doc().objects.is_empty());
        assert_eq!(s.points_placed(), 1);
        s.handle(Input::Move(Point::new(4000., 0.), NO), 1);
        assert_eq!(s.preview().dims[0].1, "4.00 m");
        click(&mut s, Point::new(0., 0.), NO); // same point again is ignored
        assert!(s.doc().objects.is_empty());
        click(&mut s, Point::new(4000., 0.), NO);
        assert!(
            matches!(s.doc().objects[0].kind, ObjectKind::Dimension { to, offset, .. } if to == Point::new(4000., 0.) && offset == 600.)
        );
        assert_eq!(s.tool(), &ToolKind::Select);
        assert!(s.pending_scale().is_none());
    }

    #[test]
    fn undo_mid_dimension_drops_the_point_not_the_last_change() {
        let mut s = state_with(vec![]);
        s.set_tool(ToolKind::Plant(builtin_plants()[7].clone()));
        click(&mut s, Point::new(5000., 5000.), NO);
        s.set_tool(ToolKind::Dimension);
        click(&mut s, Point::new(0., 0.), NO);
        assert!(s.undo(1));
        assert_eq!(s.doc().objects.len(), 1); // the plant is still there
        assert_eq!(s.points_placed(), 0);
    }

    #[test]
    fn measure_tool_stores_nothing() {
        let mut s = state_with(vec![]);
        s.set_background(Some(photo()), 0);
        s.set_tool(ToolKind::Measure);
        let c0 = s.change_count();
        click(&mut s, Point::new(0., 0.), NO);
        click(&mut s, Point::new(3000., 4000.), NO);
        assert_eq!(s.preview().dims[0].1, "5.00 m");
        assert!(s.doc().objects.is_empty());
        assert_eq!(s.change_count(), c0);
        assert!(s.pending_scale().is_none()); // not mistaken for setting the scale
        assert!(!s.is_busy()); // a finished measurement doesn't hold up saving
        click(&mut s, Point::new(1000., 0.), NO); // starts a new measurement
        assert_eq!(s.points_placed(), 1);
        s.handle(Input::Key(Key::Escape, NO), 1);
        assert!(s.preview().dims.is_empty());
        assert_eq!(s.tool(), &ToolKind::Measure);
    }

    #[test]
    fn structures_get_their_own_height() {
        use crate::catalog::{FeatureId, feature_tool};
        use loma_core::model::StructureKind;
        let mut s = state_with(vec![]);
        s.set_tool(feature_tool(FeatureId::Greenhouse));
        s.handle(Input::Down(Point::new(0., 0.), NO), 1);
        s.handle(Input::Move(Point::new(2000., 3000.), NO), 1);
        s.handle(Input::Up(Point::new(2000., 3000.), NO), 1);
        assert!(matches!(
            s.doc().objects[0].kind,
            ObjectKind::Structure { kind: StructureKind::Greenhouse, height, .. } if height == 2400.
        ));
    }

    fn move_to(s: &mut EditorState, x: f64, y: f64) {
        s.handle(Input::Move(Point::new(x, y), NO), 1);
    }

    fn bed_tool() -> ToolKind {
        ToolKind::Rect(DrawTarget::Area(AreaType::Bed))
    }

    #[test]
    fn a_rectangle_is_drawn_with_two_clicks() {
        let mut s = state_with(vec![]);
        s.set_tool(bed_tool());
        click(&mut s, Point::ZERO, NO);
        assert_eq!(s.points_placed(), 1);
        assert!(s.is_busy());
        move_to(&mut s, 2000., 1000.);
        assert_eq!(s.preview().shapes.len(), 1);
        click(&mut s, Point::new(3000., 2000.), NO);
        let ObjectKind::Area { shape, .. } = &s.doc().objects[0].kind else {
            panic!()
        };
        assert_eq!(shape.bounding_box(), Rect::new(0., 0., 3000., 2000.));
        assert_eq!(s.tool(), &ToolKind::Select);
        assert!(!s.is_busy());
    }

    #[test]
    fn two_clicks_draw_an_oval_and_shift_makes_a_circle() {
        let mut s = state_with(vec![]);
        for m in [NO, SHIFT] {
            s.set_tool(ToolKind::Ellipse(DrawTarget::Area(AreaType::Water)));
            click(&mut s, Point::ZERO, m);
            click(&mut s, Point::new(4000., 2000.), m);
        }
        let hints: Vec<_> = s
            .doc()
            .objects
            .iter()
            .map(|o| match &o.kind {
                ObjectKind::Area { shape, .. } => shape.hint,
                _ => None,
            })
            .collect();
        let oval = PrimitiveHint::Ellipse {
            rx: 2000.,
            ry: 1000.,
            rotation: 0.,
        };
        let circle = PrimitiveHint::Circle { radius: 2000. };
        assert_eq!(hints, vec![Some(oval), Some(circle)]);
    }

    #[test]
    fn a_second_click_in_the_same_place_cancels() {
        let mut s = state_with(vec![]);
        s.set_tool(bed_tool());
        click(&mut s, Point::new(1040., 1040.), NO);
        // 1.4 px away, but snapped to the next grid point
        click(&mut s, Point::new(1060., 1060.), NO);
        assert!(s.doc().objects.is_empty());
        assert!(!s.is_busy());
        assert!(s.preview().shapes.is_empty());
        assert_eq!(s.tool(), &bed_tool());
    }

    #[test]
    fn a_second_click_that_makes_no_box_keeps_waiting() {
        let mut s = state_with(vec![]);
        s.set_tool(bed_tool());
        click(&mut s, Point::ZERO, NO);
        click(&mut s, Point::new(3000., 0.), NO);
        assert!(s.doc().objects.is_empty());
        assert_eq!(s.points_placed(), 1);
        click(&mut s, Point::new(3000., 2000.), NO);
        assert_eq!(s.doc().objects.len(), 1);
    }

    #[test]
    fn a_click_alone_creates_nothing() {
        let start = |s: &mut EditorState| {
            s.set_tool(bed_tool());
            click(s, Point::ZERO, NO);
            s.handle(Input::Move(Point::new(3000., 2000.), NO), 1);
        };
        let mut s = state_with(vec![plant_at(9000., 9000., 600.)]);
        let changes = s.change_count();
        start(&mut s);
        s.switch_tool(ToolKind::Select, 1);
        assert!(!s.is_busy());
        start(&mut s);
        s.handle(Input::Key(Key::Escape, NO), 1);
        assert!(!s.is_busy());
        start(&mut s);
        // undo drops the half-drawn box, not the change before it
        assert!(s.undo(1));
        assert!(!s.is_busy());
        assert_eq!(s.doc().objects.len(), 1);
        assert_eq!(s.change_count(), changes);
    }

    #[test]
    fn area_shows_while_a_rectangle_is_drawn() {
        let mut s = state_with(vec![]);
        s.set_tool(bed_tool());
        click(&mut s, Point::ZERO, NO);
        move_to(&mut s, 3000., 2000.);
        let dims = &s.preview().dims;
        assert_eq!(dims[0].1, "3.00 m × 2.00 m");
        assert_eq!(dims[1].1, format_area(6e6, UnitSystem::Metric));
        // under the size, not on it
        assert_eq!(dims[1].0.x, dims[0].0.x);
        assert!(dims[1].0.y - dims[0].0.y >= s.viewport.px_to_mm(14.0));
    }

    #[test]
    fn area_shows_from_the_third_corner() {
        let mut s = state_with(vec![]);
        s.set_tool(ToolKind::Polygon(DrawTarget::Area(AreaType::Bed)));
        click(&mut s, Point::ZERO, NO);
        move_to(&mut s, 3000., 0.);
        assert_eq!(s.preview().dims.len(), 1);
        click(&mut s, Point::new(3000., 0.), NO);
        move_to(&mut s, 3000., 2000.);
        let dims = &s.preview().dims;
        assert_eq!(dims[0].1, "2.00 m");
        assert_eq!(dims[1].1, format_area(3e6, UnitSystem::Metric));
        assert!(dims[1].0.distance(Point::new(2000., 2000. / 3.)) < 1e-6);
    }

    #[test]
    fn lines_and_walls_show_no_area() {
        let mut s = state_with(vec![]);
        let wall = LineTarget::Wall {
            thickness: 300.,
            height: 2500.,
        };
        for target in [LineTarget::Path { width: 900. }, wall] {
            s.set_tool(ToolKind::Polyline(target));
            click(&mut s, Point::ZERO, NO);
            click(&mut s, Point::new(3000., 0.), NO);
            move_to(&mut s, 3000., 2000.);
            assert_eq!(s.preview().dims.len(), 1);
        }
    }
}
