//! The editor as the UI sees it: document + history, view, selection and the active tool.

use std::collections::{HashMap, HashSet};

use kurbo::{Rect, Vec2};
use loma_core::command::{Command, CommandError};
use loma_core::editor::Editor;
use loma_core::geometry::{Point, spaces, wall_corners, wall_outlines, wall_tees};
use loma_core::model::{
    BackgroundImage, CalibrationError, Document, LayerId, Object, ObjectId, ObjectKind,
};
use loma_core::query::{
    SnapKind, SnapResult, SnapSettings, clamp_at, hit_test_selectable_where, snap, wall_frame,
    wall_lines,
};
use loma_core::units::{UnitSystem, parse_length};

use crate::inspector::{Field, FieldError, apply_field, field_value};
use crate::objects::{object_bounds_in, object_vertices, translate_kind};
use crate::render::{outline, outline_in};
use crate::tools::{Input, Key, Modifiers, Preview, ToolKind};
use crate::viewport::{Viewport, reveal};

/// Pointer travel (px) below which a press counts as a click.
const DRAG_THRESHOLD_PX: f64 = 3.0;
/// The least (mm) fitting the view to the content shows along its longer side.
const MIN_FIT_MM: f64 = 10_000.0;
/// The least a fit shows the other way, mm.
const MIN_FIT_SIDE_MM: f64 = 1_000.0;
/// Room left around a fitted plan, px.
const FIT_MARGIN_PX: f64 = 40.0;
/// Room left between what is selected and the panel beside it, px.
const REVEAL_MARGIN_PX: f64 = 12.0;
/// Wall ends this close (mm) share a corner, as the joins see it.
const SAME_CORNER_MM: f64 = 1.0;
/// A wall following the wall it ends on is never left shorter than this (mm).
const SHORTEST_FOLLOWER: f64 = 100.0;
/// Offset of duplicated objects.
const DUPLICATE_OFFSET: Vec2 = Vec2::new(500.0, 500.0);
/// A copied house stands at least this far from the original (mm).
const CLEAR_OF_HOUSE: f64 = 1000.0;

/// Why a typed scale distance couldn't be applied.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum ScaleError {
    NoBackground,
    NotALength,
    MustBePositive,
    SamePoint,
}

impl ScaleError {
    pub fn message(&self, s: &crate::strings::Strings) -> &'static str {
        match self {
            ScaleError::NoBackground => s.hint_scale_need_photo,
            ScaleError::NotALength => s.err_not_a_length,
            ScaleError::MustBePositive => s.err_must_be_positive,
            ScaleError::SamePoint => s.scale_same_point,
        }
    }
}

/// What the pointer is doing right now.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Gesture {
    Idle,
    /// Select tool: pressed on a selected object; becomes a move once dragged.
    PressedOnObject {
        start: Point,
    },
    /// Select tool: pressed on empty space; becomes a marquee once dragged.
    PressedOnEmpty {
        start: Point,
        additive: bool,
    },
    /// `anchor` is the selected corner nearest the press; it is what snaps.
    Moving {
        start: Point,
        anchor: Point,
        delta: Vec2,
    },
    Marquee {
        start: Point,
        current: Point,
        additive: bool,
    },
    /// Rectangle / ellipse tools.
    DragShape {
        start: Point,
        /// Where the first press was, unsnapped.
        raw_start: Point,
        /// The press going on now, unsnapped, to tell a click from a drag.
        pressed: Option<Point>,
        /// The first corner was clicked; the next click places the other one.
        waiting: bool,
    },
    /// Polygon / polyline tools: placed points and where the last press began.
    Poly {
        points: Vec<Point>,
        pressed: Option<Point>,
        /// Where and when a click placed a typed size: the second click of a
        /// double-click there adds nothing.
        typed_click: Option<(Point, i64)>,
    },
    /// Set-scale tool: up to two points clicked on the traced photo (world mm).
    Scale {
        points: Vec<Point>,
    },
    /// Dimension and measure tools: the points clicked so far (at most two).
    TwoPoints {
        points: Vec<Point>,
    },
    /// Stairs tool: where they start, and where the pointer went down.
    Stairs {
        foot: Point,
        press: Point,
    },
    /// Roof tool: where a piece starts, and where the pointer went down.
    Roof {
        start: Point,
        press: Point,
    },
    /// Dragging a handle of the selected object. `at` is where the handle was,
    /// `press` where the pointer went down; `result` is the reshaped object so far.
    Handle {
        kind: crate::handles::HandleKind,
        at: Point,
        press: Point,
        moved: bool,
        result: Option<loma_core::model::ObjectKind>,
    },
}

/// Design changes the layout; Garden looks after the plants and never changes the layout.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Design,
    Garden,
}

pub struct EditorState {
    pub viewport: Viewport,
    pub selection: Vec<ObjectId>,
    /// Grid spacing in mm.
    pub grid: f64,
    pub snap_grid: bool,
    pub snap_objects: bool,
    pub snap_radius_px: f64,
    pub hit_radius_px: f64,
    pub(crate) editor: Editor,
    pub(crate) tool: ToolKind,
    pub(crate) gesture: Gesture,
    pub(crate) preview: Preview,
    /// Where the pointer last was while drawing (world mm, unsnapped). None
    /// after a click, until it moves: a finger has no direction then.
    pub(crate) aim: Option<(Point, Modifiers)>,
    /// The size box: what is typed, while it is open.
    pub(crate) size: Option<crate::sizing::SizeEntry>,
    /// What the pointer gives now, for the box's empty fields.
    pub(crate) live_size: Option<(String, String)>,
    /// Point editing of one object, if active.
    pub(crate) node: Option<crate::handles::NodeEdit>,
    /// The layer the person chose for new objects.
    pub(crate) active: Option<LayerId>,
    /// Successful document changes so far (for autosave).
    changes: u64,
    pub(crate) mode: Mode,
    /// A one-off message about the last click (e.g. a room that isn't enclosed).
    pub(crate) notice: Option<&'static str>,
    /// Garden or House: what is being worked on.
    pub(crate) part: crate::part::Part,
    /// The floor last worked on in House; see `floor()`.
    pub(crate) floor: Option<loma_core::model::StoreyId>,
    /// The view the last fit gave. While the view is still that one, a new
    /// window size fits again instead of keeping its middle.
    fitted: Option<Viewport>,
}

impl EditorState {
    pub fn new(mut doc: Document, width_px: f64, height_px: f64) -> EditorState {
        doc.repair();
        let mut s = EditorState {
            viewport: Viewport::new(width_px, height_px),
            selection: Vec::new(),
            grid: 100.0,
            snap_grid: true,
            snap_objects: true,
            snap_radius_px: 8.0,
            hit_radius_px: 6.0,
            editor: Editor::new(doc),
            tool: ToolKind::Select,
            gesture: Gesture::Idle,
            preview: Preview::default(),
            aim: None,
            size: None,
            live_size: None,
            node: None,
            active: None,
            changes: 0,
            mode: Mode::Design,
            notice: None,
            part: crate::part::Part::Garden,
            floor: None,
            fitted: None,
        };
        s.fit_to_content();
        s
    }

    pub fn doc(&self) -> &Document {
        self.editor.doc()
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Switch between Design and Garden. Abandons any gesture or point editing.
    /// Entering Garden keeps only plants and hedges selected.
    pub fn set_mode(&mut self, mode: Mode) {
        // plant care is for the garden
        let mode = if self.part == crate::part::Part::House {
            Mode::Design
        } else {
            mode
        };
        self.tool = ToolKind::Select;
        self.node = None;
        self.cancel_gesture();
        self.mode = mode;
        if mode == Mode::Garden {
            let doc = self.editor.doc();
            self.selection
                .retain(|id| doc.object(*id).is_some_and(crate::care::is_gardenable));
        }
    }

    /// What is being worked on.
    pub fn part(&self) -> crate::part::Part {
        self.part
    }

    /// Work on the garden or the house: clears the selection, goes back to
    /// the select tool, and leaves plant care for the house.
    pub fn set_part(&mut self, part: crate::part::Part) {
        if part == self.part {
            return;
        }
        self.part = part;
        self.selection.clear();
        self.notice = None;
        self.set_mode(Mode::Design);
    }

    /// True when `o` can be picked in the current part.
    pub(crate) fn pickable(&self, o: &Object) -> bool {
        crate::part::in_part(&o.kind, self.part)
    }

    /// Garden mode: a tap at `p` selects the plant or hedge there (topmost on a
    /// visible layer, locks ignored). `additive` toggles it in the selection
    /// instead. A tap on nothing else clears the selection unless additive.
    pub fn garden_tap(&mut self, p: Point, additive: bool) {
        if self.mode != Mode::Garden {
            return;
        }
        let tolerance = self.viewport.px_to_mm(self.hit_radius_px);
        let hit = loma_core::query::hit_test_where(&self.view(), p, tolerance, |o| {
            crate::care::is_gardenable(o)
                || matches!(o.kind, loma_core::model::ObjectKind::Sensor { .. })
        });
        match (hit, additive) {
            (Some(id), true) => {
                if let Some(i) = self.selection.iter().position(|s| *s == id) {
                    self.selection.remove(i);
                } else {
                    self.selection.push(id);
                }
            }
            (Some(id), false) => self.selection = vec![id],
            (None, true) => {}
            (None, false) => self.selection.clear(),
        }
    }

    pub fn tool(&self) -> &ToolKind {
        &self.tool
    }

    /// Switch tools, abandoning any gesture in progress.
    /// A one-off message about the last click, to show until the next one.
    pub fn notice(&self) -> Option<&'static str> {
        self.notice
    }

    pub fn set_tool(&mut self, tool: ToolKind) {
        if self.mode == Mode::Garden {
            return;
        }
        self.notice = None;
        self.tool = tool;
        self.node = None;
        self.cancel_gesture();
    }

    /// Switch tools the way a person expects: a line or shape being drawn is
    /// finished first (if it has enough points), not thrown away.
    pub fn switch_tool(&mut self, tool: ToolKind, now_ms: i64) {
        if self.points_placed() > 0 {
            if self.checked_size().is_none() {
                self.size = None; // a wrong size must not lose the rest
            }
            self.handle(Input::Key(Key::Enter, Modifiers::default()), now_ms);
            if self.size.take().is_some() {
                // it couldn't be placed after all (only an angle): finish the rest
                self.handle(Input::Key(Key::Enter, Modifiers::default()), now_ms);
            }
        }
        self.set_tool(tool);
    }

    /// How many points the shape or line being drawn has (0 when not drawing one).
    pub fn points_placed(&self) -> usize {
        match &self.gesture {
            Gesture::Poly { points, .. }
            | Gesture::Scale { points }
            | Gesture::TwoPoints { points } => points.len(),
            Gesture::DragShape { waiting: true, .. } => 1,
            _ => 0,
        }
    }

    pub fn preview(&self) -> &Preview {
        &self.preview
    }

    pub(crate) fn cancel_gesture(&mut self) {
        self.gesture = Gesture::Idle;
        self.preview = Preview::default();
        self.aim = None;
        self.size = None;
        self.live_size = None;
    }

    pub fn handle(&mut self, input: Input, now_ms: i64) {
        if self.mode == Mode::Garden {
            return;
        }
        if matches!(input, Input::Down(..) | Input::Key(..)) {
            self.notice = None;
        }
        match self.tool {
            ToolKind::Select => self.handle_select(input, now_ms),
            _ => self.handle_draw(input, now_ms),
        }
    }

    /// Undo. While drawing a polygon or line this removes the last placed point instead.
    /// Increases by one on every successful document change. Never decreases.
    pub fn change_count(&self) -> u64 {
        self.changes
    }

    /// True while a pointer gesture or a half-drawn polygon/line is in progress.
    pub fn is_busy(&self) -> bool {
        match &self.gesture {
            Gesture::Idle => false,
            // a finished measurement just stays on screen
            Gesture::TwoPoints { points } => points.len() < 2,
            _ => true,
        }
    }

    /// Replace the document (opening another design). Clears history, selection
    /// and any gesture, keeps the viewport size and fits to the new content.
    /// Leaves `change_count` unchanged. A document without layers gets one.
    pub fn open_document(&mut self, mut doc: Document) {
        doc.repair();
        self.editor = Editor::new(doc);
        self.selection.clear();
        self.node = None;
        self.floor = None;
        self.active = None;
        self.cancel_gesture();
        self.fit_to_content();
    }

    /// Go on working on a copy of the open design, named after it. What is
    /// selected, half drawn or in the history stays as it is.
    pub fn become_copy(&mut self, id: uuid::Uuid) {
        let name = format!("{}{}", self.doc().name, crate::strings::EN.copy_suffix);
        self.editor.become_copy(id, name);
    }

    pub fn undo(&mut self, now_ms: i64) -> bool {
        // "Undo brings it back" is said and done
        self.notice = None;
        if let Gesture::Poly { points, .. } = &mut self.gesture
            && points.pop().is_some()
        {
            self.size = None;
            self.preview.shapes.clear();
            self.preview.dims.clear();
            if self.points_placed() > 0 {
                crate::draw::refresh(self);
            }
            return true;
        }
        // half-placed dimension or measurement: undo drops that point
        if let Gesture::TwoPoints { points } = &self.gesture
            && points.len() == 1
        {
            self.cancel_gesture();
            return true;
        }
        // so does a rectangle or oval with one corner
        if matches!(self.gesture, Gesture::DragShape { waiting: true, .. }) {
            self.cancel_gesture();
            return true;
        }
        if self.mode == Mode::Garden
            && !self.editor.next_undo().is_some_and(Command::is_layout_free)
        {
            return false;
        }
        let before = self.before_change();
        let done = self.editor.undo(now_ms);
        if done {
            self.changes += 1;
            self.go_to_change(&before);
        }
        self.after_history_change();
        done
    }

    pub fn redo(&mut self, now_ms: i64) -> bool {
        if self.mode == Mode::Garden
            && !self.editor.next_redo().is_some_and(Command::is_layout_free)
        {
            return false;
        }
        let before = self.before_change();
        let done = self.editor.redo(now_ms);
        if done {
            self.changes += 1;
            self.go_to_change(&before);
        }
        self.after_history_change();
        done
    }

    fn after_history_change(&mut self) {
        let doc = self.editor.doc();
        self.selection.retain(|id| doc.object(*id).is_some());
        if let Some(n) = &mut self.node {
            n.vertex = None;
        }
        self.cancel_gesture();
    }

    pub fn can_undo(&self) -> bool {
        match self.mode {
            Mode::Design => self.editor.can_undo(),
            Mode::Garden => self.editor.next_undo().is_some_and(Command::is_layout_free),
        }
    }

    pub fn can_redo(&self) -> bool {
        match self.mode {
            Mode::Design => self.editor.can_redo(),
            Mode::Garden => self.editor.next_redo().is_some_and(Command::is_layout_free),
        }
    }

    fn unlocked_selection(&self) -> Vec<&Object> {
        self.doc()
            .objects
            .iter()
            .filter(|o| !o.locked && self.selection.contains(&o.id))
            .collect()
    }

    /// Delete selected (unlocked) objects as one undo step.
    pub fn delete_selection(&mut self, now_ms: i64) {
        let commands: Vec<_> = self
            .unlocked_selection()
            .iter()
            .map(|o| Command::Delete { id: o.id })
            .collect();
        if !commands.is_empty() {
            self.execute(Command::Batch { commands }, now_ms);
        }
        self.selection.clear();
    }

    /// How far copies of `originals` land from them: half a metre, but walls
    /// that close off rooms go beside every wall already there, since a house
    /// lying across another would cut up its rooms.
    fn copy_offset(&self, originals: &[Object]) -> Vec2 {
        let copied = |id: ObjectId| originals.iter().any(|o| o.id == id);
        let lines = wall_lines(&self.view());
        let outlines = wall_outlines(&lines);
        let boxes = |of_copy: bool| {
            (lines.iter().zip(&outlines))
                .filter(move |(l, _)| copied(l.id) == of_copy)
                .filter_map(|(_, w)| {
                    let ring = w.polygon();
                    let first = Rect::from_points(*ring.first()?, *ring.first()?);
                    Some(ring.iter().fold(first, |b, p| b.union_pt(*p)))
                })
        };
        let own: Vec<_> = (lines.iter().filter(|l| copied(l.id)).copied()).collect();
        if spaces(&wall_outlines(&own)).is_empty() {
            return DUPLICATE_OFFSET;
        }
        let Some(house) = boxes(true).reduce(|a, b| a.union(b)) else {
            return DUPLICATE_OFFSET;
        };
        let step = ((house.width() + CLEAR_OF_HOUSE) / 500.0).ceil() * 500.0;
        let others: Vec<Rect> = boxes(false).collect();
        let mut off = Vec2::new(step, 0.0);
        while others.iter().any(|o| (house + off).overlaps(*o)) {
            off.x += step;
        }
        off
    }

    /// Copy the selection beside it (`copy_offset`) and select the copies.
    pub fn duplicate_selection(&mut self, now_ms: i64) {
        let doc = self.doc();
        let originals: Vec<Object> = doc
            .objects
            .iter()
            .filter(|o| self.selection.contains(&o.id))
            .cloned()
            .collect();
        let Some(top) = originals.iter().filter_map(|o| doc.index_of(o.id)).max() else {
            return;
        };
        let offset = self.copy_offset(&originals);
        let new_ids: std::collections::HashMap<ObjectId, ObjectId> =
            originals.iter().map(|o| (o.id, ObjectId::new())).collect();
        let copies: Vec<Object> = originals
            .into_iter()
            .map(|o| {
                let kind = match &o.kind {
                    // a door copied with its wall goes on the copied wall;
                    // copied alone, it goes beside the original on the same wall
                    ObjectKind::Opening { on, .. } => match new_ids.get(&on.wall) {
                        Some(copy) => {
                            let mut k = o.kind.clone();
                            if let ObjectKind::Opening { on, .. } = &mut k {
                                on.wall = *copy;
                            }
                            k
                        }
                        None => crate::house::slide_opening(doc, &o.kind, DUPLICATE_OFFSET),
                    },
                    k => translate_kind(k, offset),
                };
                Object {
                    id: new_ids[&o.id],
                    kind,
                    revision: 0,
                    locked: false,
                    ..o
                }
            })
            .collect();
        let ids: Vec<ObjectId> = copies.iter().map(|o| o.id).collect();
        let commands = copies
            .into_iter()
            .enumerate()
            .map(|(i, object)| Command::Insert {
                object,
                index: top + 1 + i,
            })
            .collect();
        // a copy brings its own rooms: its walls make and cut none until they
        // are moved to where they belong
        if self.run(Command::Batch { commands }, now_ms, false).is_ok() {
            self.selection = ids;
            if offset != DUPLICATE_OFFSET {
                self.notice = Some(crate::strings::EN.copy_beside);
            }
        }
    }

    /// Replace one object (inspector edits, lock toggles, dragged handles).
    /// Walls sharing a corner that moves come along.
    pub fn replace_object(&mut self, object: Object, now_ms: i64) -> Result<(), CommandError> {
        let object = self.settled(object);
        let along = self.carried_along(&[(object.id, object.kind.clone())]);
        if along.is_empty() {
            return self.try_execute(Command::Replace { object }, now_ms);
        }
        let commands = std::iter::once(object)
            .chain(along)
            .map(|object| Command::Replace { object })
            .collect();
        self.try_execute(Command::Batch { commands }, now_ms)
    }

    /// Walls that end on a wall in `changed` or `walls` get longer or shorter
    /// along their own line to end on it still, and join `walls`. One that
    /// can't (`follow_host`) stays.
    fn stretch_to_hosts(
        &self,
        changed: &[(ObjectId, ObjectKind)],
        walls: &mut Vec<Object>,
        free: impl Fn(&Object) -> bool,
    ) {
        let view = self.view();
        let doc = &*view;
        let lines = wall_lines(doc);
        let tees = wall_tees(&lines);
        if tees.is_empty() {
            return;
        }
        let corners = wall_corners(&lines);
        let mut done: HashSet<(ObjectId, usize)> = HashSet::new();
        // a wall that follows may turn, and take along walls ending on it
        while let Some((stem, end, to)) = tees.iter().find_map(|&(stem, end, host)| {
            let now = |id: ObjectId| {
                (changed.iter().find(|(c, _)| *c == id).map(|(_, k)| k))
                    .or_else(|| walls.iter().find(|w| w.id == id).map(|w| &w.kind))
            };
            let was = |id| doc.object(id).map(|o| &o.kind);
            let new_host = now(host).filter(|k| was(host) != Some(k))?;
            if done.contains(&(stem, end)) || !doc.object(stem).is_some_and(&free) {
                return None;
            }
            let to = follow_host(
                was(stem)?,
                now(stem).or(was(stem))?,
                end,
                was(host)?,
                new_host,
            )?;
            Some((stem, end, to))
        }) {
            // walls sharing the end go with it
            let alone = vec![(stem, end)];
            let corner = corners.iter().find(|c| c.contains(&(stem, end)));
            for &(id, e) in corner.unwrap_or(&alone) {
                done.insert((id, e));
                let at = match walls.iter().position(|w| w.id == id) {
                    Some(i) => i,
                    None => {
                        let Some(o) = doc.object(id).filter(|o| free(o)) else {
                            continue;
                        };
                        walls.push(o.clone());
                        walls.len() - 1
                    }
                };
                if let ObjectKind::Wall { start, end, .. } = &mut walls[at].kind {
                    *(if e == 0 { start } else { end }) = to;
                }
            }
        }
    }

    /// What else changes when the objects in `changed` become these: walls
    /// ending at a corner that moves stretch to it, and walls ending on a wall
    /// that moves reach for it, so a house stays closed,
    /// and doors and windows on a stretched wall stay where they are.
    pub(crate) fn carried_along(&self, changed: &[(ObjectId, ObjectKind)]) -> Vec<Object> {
        fn ends(k: &ObjectKind) -> Option<[Point; 2]> {
            match *k {
                ObjectKind::Wall { start, end, .. } => Some([start, end]),
                _ => None,
            }
        }
        let view = self.view();
        let doc = &*view;
        // where each moved wall end goes
        let mut moved: HashMap<(ObjectId, usize), Point> = HashMap::new();
        for (id, new) in changed {
            if let (Some(old), Some(new)) = (doc.object(*id).and_then(|o| ends(&o.kind)), ends(new))
            {
                for e in (0..2).filter(|&e| old[e] != new[e]) {
                    moved.insert((*id, e), new[e]);
                }
            }
        }
        if moved.is_empty() {
            return Vec::new();
        }
        let is_changed = |id: ObjectId| changed.iter().any(|(c, _)| *c == id);
        let free = |o: &Object| {
            !is_changed(o.id)
                && !o.locked
                && doc.layer(o.layer).is_some_and(|l| l.visible && !l.locked)
        };
        let mut walls: Vec<Object> = Vec::new();
        for corner in wall_corners(&wall_lines(doc)) {
            let Some(to) = corner.iter().find_map(|k| moved.get(k)) else {
                continue;
            };
            for &(id, e) in &corner {
                let at = match walls.iter().position(|w| w.id == id) {
                    Some(i) => i,
                    None => {
                        let Some(o) = doc.object(id).filter(|o| free(o)) else {
                            continue;
                        };
                        walls.push(o.clone());
                        walls.len() - 1
                    }
                };
                if let ObjectKind::Wall { start, end, .. } = &mut walls[at].kind {
                    *(if e == 0 { start } else { end }) = *to;
                }
            }
        }
        self.stretch_to_hosts(changed, &mut walls, free);
        walls.retain(|w| ends(&w.kind).is_some_and(|[a, b]| a.distance(b) > SAME_CORNER_MM));

        let mut doors = Vec::new();
        for o in &doc.objects {
            let ObjectKind::Opening { on, width, .. } = o.kind else {
                continue;
            };
            let new = walls
                .iter()
                .map(|w| (w.id, &w.kind))
                .chain(changed.iter().map(|(id, k)| (*id, k)))
                .find(|(id, _)| *id == on.wall)
                .and_then(|(_, k)| ends(k));
            let (Some(old), Some([start, end])) = (wall_frame(doc, on.wall), new) else {
                continue;
            };
            let along = end - start;
            // a wall moved whole takes its doors with it
            if is_changed(o.id)
                || start == old.start
                || (along - old.dir * old.len).hypot() < 1e-6
                || along.hypot() < 1e-6
            {
                continue;
            }
            // one that no longer fits is left for `follow_ups` to remove
            if clamp_at(along.hypot(), on.at, width).is_none() {
                continue;
            }
            let was = old.start + old.dir * on.at;
            let mut o = o.clone();
            if let ObjectKind::Opening { on, .. } = &mut o.kind {
                on.at = (was - start).dot(along / along.hypot()).max(0.0);
            }
            doors.push(o);
        }
        walls.extend(doors);
        walls
    }

    /// The selected objects, if they're all house walls and there's more than one.
    fn selected_walls(&self) -> Option<Vec<&Object>> {
        let walls: Vec<_> = self
            .selection
            .iter()
            .filter_map(|id| self.doc().object(*id))
            .collect();
        (walls.len() > 1
            && walls
                .iter()
                .all(|o| matches!(o.kind, ObjectKind::Wall { .. })))
        .then_some(walls)
    }

    /// What the selected walls all have in common for `field` ("" when they
    /// differ). None unless several house walls, and nothing else, are selected.
    pub fn shared_wall_value(&self, field: Field) -> Option<String> {
        let walls = self.selected_walls()?;
        let first = field_value(walls[0], field, self.doc().units);
        let same = walls
            .iter()
            .all(|w| field_value(w, field, self.doc().units) == first);
        Some(if same { first } else { String::new() })
    }

    /// Whether every selected wall is locked. None as for `shared_wall_value`.
    pub fn walls_locked(&self) -> Option<bool> {
        Some(self.selected_walls()?.iter().all(|w| w.locked))
    }

    /// Set `field` on every selected wall, in one undo step.
    pub fn edit_walls(&mut self, field: Field, input: &str, now_ms: i64) -> Result<(), FieldError> {
        let units = self.doc().units;
        let edited = self
            .selected_walls()
            .unwrap_or_default()
            .into_iter()
            .map(|w| apply_field(w, field, input, units))
            .collect::<Result<Vec<_>, _>>()?;
        self.replace_changed(edited, now_ms);
        Ok(())
    }

    /// Lock or unlock every selected wall, in one undo step.
    pub fn lock_walls(&mut self, locked: bool, now_ms: i64) {
        let edited = self
            .selected_walls()
            .unwrap_or_default()
            .into_iter()
            .map(|w| Object {
                locked,
                ..w.clone()
            })
            .collect();
        self.replace_changed(edited, now_ms);
    }

    /// Replace those of `objects` that differ, in one undo step.
    pub(crate) fn replace_changed(&mut self, objects: Vec<Object>, now_ms: i64) {
        let commands: Vec<_> = objects
            .into_iter()
            .filter(|o| self.doc().object(o.id) != Some(o))
            .map(|object| Command::Replace { object })
            .collect();
        if !commands.is_empty() {
            self.execute(Command::Batch { commands }, now_ms);
        }
    }

    /// The selection moved by `delta`, and what that carries along.
    fn moved_selection(&self, delta: Vec2) -> Vec<Object> {
        let mut out: Vec<Object> = self
            .unlocked_selection()
            .into_iter()
            .map(|o| Object {
                kind: self.moved_kind(o, delta),
                ..o.clone()
            })
            .collect();
        let changed: Vec<_> = out.iter().map(|o| (o.id, o.kind.clone())).collect();
        out.extend(self.carried_along(&changed));
        out
    }

    /// Add, change or remove the traced photo (undoable).
    pub fn set_background(&mut self, bg: Option<BackgroundImage>, now_ms: i64) {
        if self.doc().background != bg {
            self.execute(Command::SetBackground { background: bg }, now_ms);
        }
    }

    /// After two clicks with the set-scale tool: the two points in photo pixels
    /// and their current distance on the plan (mm).
    pub fn pending_scale(&self) -> Option<(Point, Point, f64)> {
        let bg = self.doc().background.as_ref()?;
        match &self.gesture {
            Gesture::Scale { points } if points.len() == 2 => Some((
                bg.world_to_px(points[0]),
                bg.world_to_px(points[1]),
                points[0].distance(points[1]),
            )),
            _ => None,
        }
    }

    /// Rescale the photo so the two clicked points are `input` apart (e.g. "6 m").
    pub fn apply_scale(&mut self, input: &str, now_ms: i64) -> Result<(), ScaleError> {
        let Some(mut bg) = self.doc().background.clone() else {
            return Err(ScaleError::NoBackground);
        };
        let Some((a, b, _)) = self.pending_scale() else {
            return Err(ScaleError::SamePoint);
        };
        let real = parse_length(input, self.doc().units).map_err(|_| ScaleError::NotALength)?;
        if real <= 0.0 {
            return Err(ScaleError::MustBePositive);
        }
        bg.calibrate_about(a, b, real).map_err(|e| match e {
            CalibrationError::SamePoint => ScaleError::SamePoint,
            CalibrationError::InvalidDistance => ScaleError::MustBePositive,
        })?;
        self.set_background(Some(bg), now_ms);
        self.set_tool(ToolKind::Select);
        Ok(())
    }

    /// Rename the design (undoable). Blank names are ignored.
    pub fn rename(&mut self, name: &str, now_ms: i64) {
        let name = name.trim();
        if !name.is_empty() && name != self.doc().name {
            self.execute(
                Command::Rename {
                    name: name.to_string(),
                },
                now_ms,
            );
        }
    }

    /// Set or clear a garden list price (per metric unit, undoable).
    /// Negative or non-finite prices are ignored.
    pub fn set_price(&mut self, key: &str, price: Option<f64>, now_ms: i64) {
        if price.is_some_and(|p| !p.is_finite() || p < 0.0)
            || self.doc().prices.get(key).copied() == price
        {
            return;
        }
        self.execute(
            Command::SetPrice {
                key: key.to_string(),
                price,
            },
            now_ms,
        );
    }

    /// Point true north at `degrees` clockwise from plan-up (undoable).
    /// Returns false when nothing changed: a bad or unchanged value, or Garden mode.
    pub fn set_north(&mut self, degrees: f64, now_ms: i64) -> bool {
        if !degrees.is_finite() {
            return false;
        }
        let degrees = crate::compass::normalize(degrees);
        if degrees == self.doc().north {
            return false;
        }
        self.execute(Command::SetNorth { degrees }, now_ms)
    }

    /// Set where the garden is (undoable); `None` forgets it. Returns false
    /// when nothing changed: a bad or unchanged place, or Garden mode.
    pub fn set_location(
        &mut self,
        location: Option<loma_core::model::GeoPoint>,
        now_ms: i64,
    ) -> bool {
        let location = match location {
            Some(p) => match loma_core::model::GeoPoint::new(p.lat, p.lon) {
                Some(p) => Some(p),
                None => return false,
            },
            None => None,
        };
        if location == self.doc().location {
            return false;
        }
        self.execute(Command::SetLocation { location }, now_ms)
    }

    /// Set where the garden is and its time zone together, as one undo step.
    /// Forgetting the place forgets the zone. Returns false when nothing
    /// changed: a bad or unchanged place, or Garden mode.
    pub fn set_place(
        &mut self,
        location: Option<loma_core::model::GeoPoint>,
        zone: Option<String>,
        now_ms: i64,
    ) -> bool {
        let location = match location {
            Some(p) => match loma_core::model::GeoPoint::new(p.lat, p.lon) {
                Some(p) => Some(p),
                None => return false,
            },
            None => None,
        };
        let zone = location.and(zone).filter(|z| !z.trim().is_empty());
        let mut commands = Vec::new();
        if location != self.doc().location {
            commands.push(Command::SetLocation { location });
        }
        if zone != self.doc().time_zone {
            commands.push(Command::SetTimeZone { zone });
        }
        match commands.len() {
            0 => false,
            1 => self.execute(commands.remove(0), now_ms),
            _ => self.execute(Command::Batch { commands }, now_ms),
        }
    }

    /// Change the garden's time zone (undoable; not in Garden mode).
    pub fn set_time_zone(&mut self, zone: Option<String>, now_ms: i64) -> bool {
        let zone = zone.filter(|z| !z.trim().is_empty());
        zone != self.doc().time_zone && self.execute(Command::SetTimeZone { zone }, now_ms)
    }

    /// Show times in the device's clock (true) or the garden's (undoable).
    pub fn set_device_time(&mut self, on: bool, now_ms: i64) -> bool {
        on != self.doc().device_time && self.execute(Command::SetDeviceTime { on }, now_ms)
    }

    /// Gravel depth for the garden list (mm, undoable); bad values are ignored.
    pub fn set_gravel_depth(&mut self, depth_mm: f64, now_ms: i64) {
        if depth_mm.is_finite() && depth_mm > 0.0 && self.doc().gravel_depth != Some(depth_mm) {
            self.execute(
                Command::SetGravelDepth {
                    depth: Some(depth_mm),
                },
                now_ms,
            );
        }
    }

    /// What the garden list's prices are in (undoable).
    pub fn set_currency(&mut self, currency: &str, now_ms: i64) {
        let currency = currency.trim();
        if currency != self.doc().currency {
            self.execute(
                Command::SetCurrency {
                    currency: currency.to_string(),
                },
                now_ms,
            );
        }
    }

    pub fn set_units(&mut self, units: UnitSystem, now_ms: i64) {
        if self.doc().units != units {
            self.execute(Command::SetUnits { units }, now_ms);
            if self.size_kind().is_some() {
                crate::draw::refresh(self); // a bare number typed now means another length
            }
        }
    }

    /// The bounds of each visible object; on a floor with nothing on it yet,
    /// of the other floors'.
    fn visible_bounds(&self) -> Vec<Rect> {
        let bounds = |doc: &Document| -> Vec<Rect> {
            doc.objects
                .iter()
                .filter(|o| doc.layer(o.layer).is_some_and(|l| l.visible))
                .filter(|o| !matches!(o.kind, ObjectKind::Opening { .. }))
                .map(|o| object_bounds_in(doc, o))
                .collect()
        };
        let here = bounds(&self.view());
        if here.is_empty() {
            bounds(self.doc())
        } else {
            here
        }
    }

    /// The bounds of everything visible. None when there is nothing to see.
    pub fn content_bounds(&self) -> Option<Rect> {
        self.visible_bounds().into_iter().reduce(|a, b| a.union(b))
    }

    /// Zoom to show every visible object (or a 20 × 20 m area when empty).
    pub fn fit_to_content(&mut self) {
        self.fit_in(self.viewport.area());
    }

    /// The same, in the `free` part of the canvas (px).
    pub fn fit_in(&mut self, free: Rect) {
        let bounds = self
            .content_bounds()
            .unwrap_or(Rect::new(0.0, 0.0, 20_000.0, 20_000.0));
        // never closer than 10 m along the longer side, so a single pin or
        // plant has ground around it; a straight line still has some height
        let grow = ((MIN_FIT_MM - bounds.width().max(bounds.height())) / 2.0).max(0.0);
        let bounds = bounds.inflate(grow, grow);
        let flat = |size: f64| ((MIN_FIT_SIDE_MM - size) / 2.0).max(0.0);
        let bounds = bounds.inflate(flat(bounds.width()), flat(bounds.height()));
        self.viewport.fit_in(bounds, free, FIT_MARGIN_PX);
        self.fitted = Some(self.viewport);
    }

    /// How far the drawing has to move, px, to bring what is selected out from
    /// under the panels, which leave the `free` part of the canvas (px). Only
    /// what they cover counts, not what the canvas itself cuts off. None when
    /// it can stay, and while a tool goes on placing: the next one belongs where
    /// the plan was.
    pub fn slide_to_selection(&self, free: Rect) -> Option<Vec2> {
        if self.tool != ToolKind::Select {
            return None;
        }
        let canvas = self.viewport.area();
        let seen = {
            let view = self.view();
            (self.selection.iter())
                .filter_map(|id| view.object(*id))
                .map(|o| self.on_canvas(object_bounds_in(&view, o)))
                .filter(|b| b.overlaps(canvas))
                .map(|b| b.intersect(canvas))
                .reduce(|a, b| a.union(b))
        }?;
        // no margin is needed at the canvas's own edges
        let edge = |free: f64, canvas: f64, out: f64| {
            if (free - canvas).abs() < 0.5 {
                free + out
            } else {
                free
            }
        };
        let m = REVEAL_MARGIN_PX;
        let free = Rect::new(
            edge(free.x0, canvas.x0, -m),
            edge(free.y0, canvas.y0, -m),
            edge(free.x1, canvas.x1, m),
            edge(free.y1, canvas.y1, m),
        );
        let slide = reveal(seen, free, m);
        (slide.hypot() >= 0.5).then_some(slide)
    }

    /// Slide the view by `slide_to_selection`. True when it moved.
    pub fn reveal_selection(&mut self, free: Rect) -> bool {
        let Some(slide) = self.slide_to_selection(free) else {
            return false;
        };
        let fitted = self.is_fitted();
        self.viewport.pan_by(slide);
        if fitted {
            // still the plan's fitted view as far as a turned phone goes
            self.fitted = Some(self.viewport);
        }
        true
    }

    /// Whether anything of the plan is on the canvas. An empty design has
    /// nothing to lose.
    pub fn plan_in_sight(&self) -> bool {
        let (bounds, area) = (self.visible_bounds(), self.viewport.area());
        bounds.is_empty() || bounds.iter().any(|b| self.on_canvas(*b).overlaps(area))
    }

    /// Where `world` is on the canvas, px.
    fn on_canvas(&self, world: Rect) -> Rect {
        let at = |x, y| self.viewport.world_to_screen(Point::new(x, y));
        Rect::from_points(at(world.x0, world.y0), at(world.x1, world.y1))
    }

    /// The window has a new size or was turned, and the canvas is now
    /// `width` × `height` px with `free` not under panels. A fitted plan is
    /// fitted again, and so is one this would cut off or lose. Any other view
    /// keeps its middle and zoom.
    pub fn window_resized(&mut self, width: f64, height: f64, free: Rect) {
        let sized = |v: f64| v.is_finite() && v > 0.0;
        if !sized(width) || !sized(height) {
            return;
        }
        let bounds = self.content_bounds();
        // all of it on the canvas, and some of it
        let seen = |s: &Self| {
            // a pixel is rounding, not a cut
            let canvas = s.viewport.area().inflate(1.0, 1.0);
            let all = bounds.is_none_or(|b| canvas.contains_rect(s.on_canvas(b)));
            (all, s.plan_in_sight())
        };
        let fitted = self.is_fitted();
        let before = seen(self);
        self.viewport.resize(width, height);
        let after = seen(self);
        if fitted || (before.0 && !after.0) || (before.1 && !after.1) {
            self.fit_in(free);
        }
    }

    /// Whether the view is still what the last fit gave. Holding the drawing
    /// still while a panel or keyboard comes and goes leaves a little rounding.
    fn is_fitted(&self) -> bool {
        let now = self.viewport;
        self.fitted.is_some_and(|f| {
            (now.center - f.center).hypot() * f.scale < 0.5
                && (now.scale / f.scale - 1.0).abs() < 1e-6
                && (now.width - f.width).abs() < 0.5
                && (now.height - f.height).abs() < 0.5
        })
    }

    /// Whether smart guides apply: they follow "snap to objects", and Alt turns them off.
    pub(crate) fn guides_on(&self, m: Modifiers) -> bool {
        self.snap_objects && !m.alt
    }

    /// Bounds of every object on a visible layer except `exclude`, and the plot's bounds.
    pub(crate) fn guide_context(&self, exclude: &[ObjectId]) -> (Vec<Rect>, Option<Rect>) {
        let view = self.view();
        let doc = &*view;
        let mut plot = None;
        let others = doc
            .objects
            .iter()
            .filter(|o| !exclude.contains(&o.id) && doc.layer(o.layer).is_some_and(|l| l.visible))
            // a roof is over your head: nothing lines up with it
            .filter(|o| !matches!(o.kind, ObjectKind::Opening { .. } | ObjectKind::Roof { .. }))
            .map(|o| {
                let b = object_bounds_in(doc, o);
                if matches!(o.kind, loma_core::model::ObjectKind::PlotBoundary { .. }) {
                    plot = Some(b);
                }
                b
            })
            .collect();
        (others, plot)
    }

    pub(crate) fn snap_point(&self, p: Point, m: Modifiers, exclude: &[ObjectId]) -> SnapResult {
        if m.alt {
            return SnapResult {
                point: p,
                kind: SnapKind::None,
            };
        }
        let settings = SnapSettings {
            grid: self.snap_grid.then_some(self.grid),
            objects: self.snap_objects,
            radius: self.viewport.px_to_mm(self.snap_radius_px),
        };
        snap(&self.snap_view(), p, &settings, exclude)
    }

    pub(crate) fn execute(&mut self, cmd: Command, now_ms: i64) -> bool {
        self.try_execute(cmd, now_ms).is_ok()
    }

    /// The single path every document change goes through (keeps `changes` honest).
    pub(crate) fn try_execute(&mut self, cmd: Command, now_ms: i64) -> Result<(), CommandError> {
        self.run(cmd, now_ms, true)
    }

    /// As `try_execute`; without `rooms_follow`, wall changes leave rooms alone.
    fn run(&mut self, cmd: Command, now_ms: i64, rooms_follow: bool) -> Result<(), CommandError> {
        if self.mode == Mode::Garden && !cmd.is_layout_free() {
            return Err(CommandError::LayoutLocked);
        }
        let cmd = self.on_this_floor(cmd);
        let (cmd, notice) = self.with_house_follow_ups(cmd, now_ms, rooms_follow)?;
        self.editor.execute(cmd, now_ms)?;
        self.changes += 1;
        if notice.is_some() {
            self.notice = notice;
        }
        Ok(())
    }

    pub(crate) fn drag_threshold_mm(&self) -> f64 {
        self.viewport.px_to_mm(DRAG_THRESHOLD_PX)
    }

    fn handle_select(&mut self, input: Input, now_ms: i64) {
        if matches!(self.gesture, Gesture::Handle { .. }) {
            match input {
                Input::Move(p, m) => return self.drag_handle(p, m),
                Input::Up(p, m) => {
                    self.drag_handle(p, m);
                    return self.finish_handle(now_ms);
                }
                _ => {}
            }
        }
        match input {
            Input::Down(p, m) => {
                if let Some(h) = self.handle_at(p) {
                    self.gesture = Gesture::Handle {
                        kind: h.kind,
                        at: h.at,
                        press: p,
                        moved: false,
                        result: None,
                    };
                    return;
                }
                let tol = self.viewport.px_to_mm(self.hit_radius_px);
                let hit = hit_test_selectable_where(&self.view(), p, tol, |o| self.pickable(o));
                match hit {
                    Some(id) if m.shift => {
                        if let Some(i) = self.selection.iter().position(|s| *s == id) {
                            self.selection.remove(i);
                            self.gesture = Gesture::Idle;
                        } else {
                            self.selection.push(id);
                            self.gesture = Gesture::PressedOnObject { start: p };
                        }
                    }
                    Some(id) => {
                        if !self.selection.contains(&id) {
                            self.selection = vec![id];
                        }
                        self.gesture = Gesture::PressedOnObject { start: p };
                    }
                    None => {
                        if !m.shift {
                            self.selection.clear();
                        }
                        self.node = None;
                        self.gesture = Gesture::PressedOnEmpty {
                            start: p,
                            additive: m.shift,
                        };
                    }
                }
            }
            Input::Move(p, m) => self.select_move(p, m),
            Input::Up(p, m) => {
                if self.node.is_some_and(|n| self.selection != [n.id]) {
                    self.node = None;
                }
                self.select_move(p, m);
                match std::mem::replace(&mut self.gesture, Gesture::Idle) {
                    Gesture::Moving { delta, .. } if delta.hypot() > 0.0 => {
                        let commands: Vec<_> = self
                            .moved_selection(delta)
                            .into_iter()
                            .map(|object| Command::Replace { object })
                            .collect();
                        if !commands.is_empty() {
                            self.execute(Command::Batch { commands }, now_ms);
                        }
                    }
                    Gesture::Marquee {
                        start,
                        current,
                        additive,
                    } => {
                        let rect = Rect::from_points(start, current);
                        let view = self.view();
                        let doc = &*view;
                        let inside: Vec<ObjectId> = doc
                            .objects
                            .iter()
                            .filter(|o| {
                                !o.locked
                                    && crate::part::in_part(&o.kind, self.part)
                                    && doc.layer(o.layer).is_some_and(|l| l.visible && !l.locked)
                            })
                            .filter(|o| rect.contains_rect(object_bounds_in(doc, o)))
                            .map(|o| o.id)
                            .collect();
                        drop(view);
                        if !additive {
                            self.selection.clear();
                        }
                        for id in inside {
                            if !self.selection.contains(&id) {
                                self.selection.push(id);
                            }
                        }
                    }
                    _ => {}
                }
                self.preview = Preview::default();
            }
            Input::DoubleClick(p, _) => self.node_double_click(p, now_ms),
            Input::Key(Key::Escape, _) => {
                if self.gesture == Gesture::Idle {
                    if self.node_mode() {
                        self.node = None;
                    } else {
                        self.selection.clear();
                    }
                }
                self.cancel_gesture();
            }
            Input::Key(Key::Delete | Key::Backspace, _) => {
                self.cancel_gesture();
                if self.node_mode() {
                    self.delete_selected_vertex(now_ms);
                } else {
                    self.delete_selection(now_ms);
                }
            }
            Input::Key(Key::Enter, _) => {}
        }
    }

    fn select_move(&mut self, p: Point, m: Modifiers) {
        let threshold = self.drag_threshold_mm();
        self.gesture = match std::mem::replace(&mut self.gesture, Gesture::Idle) {
            Gesture::PressedOnObject { start } if start.distance(p) > threshold => {
                let anchor = self
                    .unlocked_selection()
                    .iter()
                    .flat_map(|o| object_vertices(self.doc(), o))
                    .min_by(|a, b| a.distance(start).total_cmp(&b.distance(start)))
                    .unwrap_or(start);
                Gesture::Moving {
                    start,
                    anchor,
                    delta: Vec2::ZERO,
                }
            }
            Gesture::PressedOnEmpty { start, additive } if start.distance(p) > threshold => {
                Gesture::Marquee {
                    start,
                    current: p,
                    additive,
                }
            }
            Gesture::Marquee {
                start, additive, ..
            } => Gesture::Marquee {
                start,
                current: p,
                additive,
            },
            other => other,
        };
        match self.gesture.clone() {
            Gesture::Moving { start, anchor, .. } => {
                // Snap where the grabbed corner would land, not the cursor.
                let raw = anchor + (p - start);
                let snapped = self.snap_point(raw, m, &self.selection);
                let mut delta = snapped.point - anchor;
                let mut guides = Vec::new();
                let moving = self
                    .unlocked_selection()
                    .iter()
                    .map(|o| object_bounds_in(self.doc(), o))
                    .reduce(|a, b| a.union(b));
                if let Some(moving) = moving.filter(|_| self.guides_on(m)) {
                    let (others, plot) = self.guide_context(&self.selection);
                    // a snap to an object's corner or edge wins over alignment
                    if !matches!(snapped.kind, SnapKind::Vertex | SnapKind::Edge) {
                        let raw_delta = raw - anchor;
                        let tol = self.viewport.px_to_mm(self.snap_radius_px);
                        let g = crate::guides::move_guides(moving + raw_delta, &others, tol);
                        // alignment and equal spacing win over the grid on their axis
                        if g.aligned_x || g.spaced_x {
                            delta.x = raw_delta.x + g.shift.x;
                        }
                        if g.aligned_y || g.spaced_y {
                            delta.y = raw_delta.y + g.shift.y;
                        }
                        // draw the lines where the object actually lands
                        guides = crate::guides::exact_lines(moving + delta, &others, tol);
                    }
                    guides.extend(crate::guides::distance_guides(
                        moving + delta,
                        &others,
                        plot,
                        self.doc().units,
                    ));
                }
                let mut snapped = snapped;
                if let ([_], [o]) = (self.selection.as_slice(), &self.unlocked_selection()[..])
                    && matches!(o.kind, ObjectKind::Stairs { .. })
                {
                    let by = self.flush(&self.moved_kind(o, delta), m);
                    if by.hypot() > 1e-6 {
                        // against a wall wins over everything else
                        delta += by;
                        guides.clear();
                        snapped.kind = SnapKind::None;
                    }
                }
                self.preview = Preview {
                    guides,
                    shapes: self
                        .moved_selection(delta)
                        .iter()
                        // doors carried along stay where they're drawn
                        .filter(|o| {
                            !matches!(o.kind, ObjectKind::Opening { .. })
                                || self.selection.contains(&o.id)
                        })
                        .map(|o| match &o.kind {
                            ObjectKind::Opening { .. } => {
                                loma_core::query::opening_span(self.doc(), &o.kind).map_or_else(
                                    || outline(&o.kind),
                                    |sp| crate::render::RenderShape::Line {
                                        from: sp.a,
                                        to: sp.b,
                                    },
                                )
                            }
                            k => outline_in(self.doc(), o.storey, k),
                        })
                        .collect(),
                    snap: Some(snapped).filter(|s| s.kind != SnapKind::None),
                    ..Preview::default()
                };
                self.gesture = Gesture::Moving {
                    start,
                    anchor,
                    delta,
                };
            }
            Gesture::Marquee { start, current, .. } => {
                self.preview = Preview {
                    marquee: Some(Rect::from_points(start, current)),
                    ..Preview::default()
                };
            }
            _ => {}
        }
    }

    /// A command that changes house walls or openings, plus what must follow
    /// in the same undo step (openings kept on their walls, rooms following
    /// theirs), and what to tell about it.
    /// Refused if a door or window it adds or changes can't fit its wall.
    fn with_house_follow_ups(
        &self,
        cmd: Command,
        now_ms: i64,
        rooms_follow: bool,
    ) -> Result<(Command, Option<&'static str>), CommandError> {
        fn touches(doc: &Document, cmd: &Command) -> bool {
            let house =
                |k: &ObjectKind| matches!(k, ObjectKind::Wall { .. } | ObjectKind::Opening { .. });
            match cmd {
                Command::Insert { object, .. } | Command::Replace { object } => {
                    house(&object.kind) || doc.object(object.id).is_some_and(|o| house(&o.kind))
                }
                Command::Delete { id } => doc.object(*id).is_some_and(|o| house(&o.kind)),
                Command::Batch { commands } => commands.iter().any(|c| touches(doc, c)),
                _ => false,
            }
        }
        let before = self.doc();
        if !touches(before, &cmd) {
            return Ok((cmd, None));
        }
        let mut after = before.clone();
        after.apply(cmd.clone(), now_ms)?;
        let mut extra =
            crate::house::check_openings(before, &after).ok_or(CommandError::InvalidValue)?;
        let openings = crate::house::follow_ups(before, &after);
        // taken out though their wall is still there
        let gone = openings.iter().any(|c| match c {
            Command::Delete { id } => after.object(*id).is_some_and(|o| match &o.kind {
                ObjectKind::Opening { on, .. } => after.object(on.wall).is_some(),
                _ => false,
            }),
            _ => false,
        });
        extra.extend(openings);
        let rooms = if rooms_follow {
            crate::rooms::follow_all(before, &after)
        } else {
            Default::default()
        };
        let notice = if gone {
            Some(crate::strings::EN.opening_gone)
        } else {
            rooms.merged.then_some(crate::strings::EN.rooms_merged)
        };
        extra.extend(rooms.commands);
        extra.extend(crate::roofs::follow(before, &after));
        if extra.is_empty() {
            return Ok((cmd, None));
        }
        let mut commands = vec![cmd];
        commands.extend(extra);
        Ok((Command::Batch { commands }, notice))
    }

    /// `o` moved by `delta`: a door or window whose wall isn't moving with it
    /// slides along its wall instead.
    fn moved_kind(&self, o: &Object, delta: Vec2) -> ObjectKind {
        match &o.kind {
            ObjectKind::Opening { on, .. } if !self.selection.contains(&on.wall) => {
                crate::house::slide_opening(self.doc(), &o.kind, delta)
            }
            k => translate_kind(k, delta),
        }
    }

    /// Drawing tools; implemented in `draw.rs`.
    fn handle_draw(&mut self, input: Input, now_ms: i64) {
        crate::draw::handle(self, input, now_ms);
    }
}

/// Where end `end` of a wall goes when the wall it ends on turns from
/// `host_was` into `host`: along its own line, stopping as far short of the
/// host's line as it did. None when the two are nearly in line, the spot is
/// off the host, or too little of the wall would be left.
fn follow_host(
    was: &ObjectKind,
    stem: &ObjectKind,
    end: usize,
    host_was: &ObjectKind,
    host: &ObjectKind,
) -> Option<Point> {
    // (its far end, the way to the end that follows, how long)
    let line = |k: &ObjectKind| match *k {
        ObjectKind::Wall {
            start, end: stop, ..
        } => {
            let (from, to) = if end == 0 {
                (stop, start)
            } else {
                (start, stop)
            };
            let v = to - from;
            (v.hypot() > 1e-6).then(|| (from, v / v.hypot(), v.hypot()))
        }
        _ => None,
    };
    // how far along the wall's line it meets the host's, and along the host
    let meet = |s: (Point, Vec2, f64), h: (Point, Vec2, f64)| {
        let den = s.1.cross(h.1);
        // under 10 degrees apart
        (den.abs() >= 0.1736).then(|| {
            let gap = h.0 - s.0;
            (gap.cross(h.1) / den, gap.cross(s.1) / den)
        })
    };
    let (old, new, target) = (line(was)?, line(stem)?, line(host)?);
    let short = meet(old, line(host_was)?)?.0 - old.2;
    let (along, on_host) = meet(new, target)?;
    let len = along - short;
    let on_it = (-SAME_CORNER_MM..=target.2 + SAME_CORNER_MM).contains(&on_host);
    (on_it && len >= SHORTEST_FOLLOWER).then(|| new.0 + new.1 * len)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::builtin_plants;
    use crate::layers::ZOrder;
    use crate::objects::object_bounds;
    use crate::test_util::{NO, SHIFT, click, plant_at, state_with};
    use loma_core::model::ObjectKind;

    fn position(s: &EditorState, i: usize) -> Point {
        match s.doc().objects[i].kind {
            ObjectKind::Plant { position, .. } => position,
            _ => panic!("not a plant"),
        }
    }

    /// A 10 × 6 m lawn, the size of the small back garden, fitted to a canvas.
    fn small_garden(width: f64, height: f64) -> EditorState {
        let lawn = ObjectKind::Area {
            area_type: loma_core::model::AreaType::Lawn,
            shape: loma_core::geometry::Shape::rect(Point::ZERO, 10_000., 6_000.),
        };
        EditorState::new(crate::test_util::doc_with(vec![lawn]), width, height)
    }

    #[test]
    fn fit_uses_the_longer_side() {
        let s = small_garden(1292., 870.);
        assert!((s.viewport.scale - (1292. - 80.) / 10_000.).abs() < 1e-9);
    }

    #[test]
    fn a_lone_plant_has_ground_around_it() {
        let mut s = state_with(vec![plant_at(3000., 2000., 500.)]);
        s.fit_to_content();
        // 10 m over the shorter side of the canvas, so more over the longer
        assert!((s.viewport.scale - (500. - 80.) / 10_000.).abs() < 1e-9);
        assert_eq!(s.viewport.center, Point::new(3000., 2000.));
    }

    #[test]
    fn a_flat_line_still_fits() {
        let mut s = state_with(vec![ObjectKind::Dimension {
            from: Point::ZERO,
            to: Point::new(12_000., 0.),
            offset: 0.,
        }]);
        s.fit_to_content();
        assert!((s.viewport.scale - (1000. - 80.) / 12_000.).abs() < 1e-9);
    }

    /// Whether the whole of `small_garden` is on the canvas.
    fn all_on_screen(s: &EditorState) -> bool {
        let area = s.viewport.area().inflate(1.0, 1.0);
        [Point::ZERO, Point::new(10_000., 6_000.)]
            .iter()
            .all(|p| area.contains(s.viewport.world_to_screen(*p)))
    }

    /// The window becomes this big, with no panels over the plan.
    fn resize(s: &mut EditorState, width: f64, height: f64) {
        s.window_resized(width, height, Rect::new(0., 0., width, height));
    }

    #[test]
    fn turning_a_phone_and_back_gives_the_first_view() {
        let mut s = small_garden(390., 694.);
        let first = s.viewport;
        for _ in 0..5 {
            resize(&mut s, 787., 310.);
            assert!(all_on_screen(&s));
            assert!(s.viewport.scale > 0.03, "fitted, not just kept");
            resize(&mut s, 390., 694.);
            assert!(all_on_screen(&s));
        }
        assert_eq!(s.viewport, first);
    }

    #[test]
    fn a_fitted_view_is_fitted_beside_a_panel() {
        let mut s = small_garden(390., 694.);
        s.window_resized(787., 310., Rect::new(0., 0., 499., 310.));
        let right = s.viewport.world_to_screen(Point::new(10_000., 0.)).x;
        assert!(right <= 499., "{right}");
    }

    #[test]
    fn holding_the_drawing_still_keeps_a_view_fitted() {
        // a panel or the phone's keyboard came and went, and left rounding
        let mut s = small_garden(390., 694.);
        s.viewport.center += Vec2::new(1e-9, -1e-9);
        resize(&mut s, 787., 310.);
        assert!(s.viewport.scale > 0.03, "fitted, not just kept");
    }

    #[test]
    fn a_chosen_view_keeps_its_middle_and_zoom() {
        let mut s = small_garden(1152., 750.);
        let at = s.viewport.world_to_screen(Point::new(2000., 1000.));
        s.viewport.zoom_at(at, 3.0);
        let before = s.viewport;
        resize(&mut s, 900., 600.);
        assert_eq!(
            (s.viewport.center, s.viewport.scale),
            (before.center, before.scale)
        );
        assert_eq!((s.viewport.width, s.viewport.height), (900., 600.));
    }

    #[test]
    fn a_whole_plan_that_no_longer_fits_is_fitted() {
        let mut s = small_garden(1152., 750.);
        s.viewport.pan_by(Vec2::new(5., 0.));
        assert!(all_on_screen(&s));
        resize(&mut s, 390., 694.);
        assert!(all_on_screen(&s));
    }

    #[test]
    fn a_plan_pushed_out_by_the_resize_comes_back() {
        let mut s = small_garden(1152., 750.);
        // only its left 100 px are still on the canvas, at the right edge
        let left = s.viewport.world_to_screen(Point::ZERO).x;
        s.viewport.pan_by(Vec2::new(1052. - left, 0.));
        assert!(s.plan_in_sight() && !all_on_screen(&s));
        resize(&mut s, 600., 750.);
        assert!(s.plan_in_sight() && all_on_screen(&s));
    }

    #[test]
    fn a_plan_already_out_of_sight_is_left_alone() {
        let mut s = small_garden(1152., 750.);
        s.viewport.pan_by(Vec2::new(5000., 0.));
        assert!(!s.plan_in_sight());
        let before = s.viewport;
        resize(&mut s, 900., 600.);
        assert_eq!(
            (s.viewport.center, s.viewport.scale),
            (before.center, before.scale)
        );
        assert!(state_with(vec![]).plan_in_sight(), "nothing to lose");
    }

    #[test]
    fn an_empty_floor_shows_where_the_house_is() {
        let wall = |x0, y0, x1, y1| ObjectKind::Wall {
            start: Point::new(x0, y0),
            end: Point::new(x1, y1),
            thickness: 300.,
            height: 2500.,
        };
        let walls = vec![
            wall(50_000., 0., 60_000., 0.),
            wall(60_000., 0., 60_000., 8000.),
        ];
        let mut s = EditorState::new(crate::test_util::doc_with(walls), 1000., 500.);
        s.set_part(crate::part::Part::House);
        s.add_floor(1);
        s.fit_to_content();
        assert!((s.viewport.center.x - 55_000.).abs() < 500.);
        s.viewport.pan_by(Vec2::new(5000., 0.));
        assert!(!s.plan_in_sight());
    }

    #[test]
    fn bare_ground_between_far_things_is_out_of_sight() {
        let mut s = state_with(vec![
            plant_at(0., 0., 2000.),
            plant_at(40_000., 30_000., 2000.),
        ]);
        s.viewport.center = Point::new(20_000., 15_000.);
        assert!(!s.plan_in_sight());
        s.viewport.center = Point::new(1000., 0.);
        assert!(s.plan_in_sight());
    }

    /// Select these, with 288 px at the right under a panel.
    fn revealed(s: &mut EditorState, only: &[usize]) -> bool {
        let ids: Vec<_> = s.doc().objects.iter().map(|o| o.id).collect();
        s.selection = only.iter().map(|i| ids[*i]).collect();
        let (w, h) = (s.viewport.width, s.viewport.height);
        s.reveal_selection(Rect::new(0., 0., w - 288., h))
    }

    /// Where an object is on the canvas, px.
    fn on_screen(s: &EditorState, i: usize) -> Rect {
        s.on_canvas(object_bounds_in(s.doc(), &s.doc().objects[i]))
    }

    /// Plants 500 px apart on a 1000 × 500 canvas, 50 px wide; the middle one
    /// in its middle.
    fn row() -> EditorState {
        let at = |x| plant_at(x, 0., 1000.);
        state_with(vec![at(-8000.), at(0.), at(8000.)])
    }

    #[test]
    fn a_covered_selection_slides_into_view() {
        let mut s = row();
        let before = s.viewport;
        assert!(revealed(&mut s, &[2]));
        assert!((on_screen(&s, 2).x1 - 700.).abs() < 1e-6);
        assert_eq!(s.viewport.scale, before.scale);
        assert_eq!(s.viewport.center.y, before.center.y);
        assert!(!revealed(&mut s, &[2]), "once is enough");
        assert!(!revealed(&mut s, &[1]), "in view already");
    }

    #[test]
    fn the_view_stays_while_more_is_being_placed() {
        let mut s = row();
        s.set_tool(ToolKind::Plant(crate::catalog::builtin_plants()[0].clone()));
        assert!(!revealed(&mut s, &[2]));
        s.set_tool(ToolKind::Select);
        assert!(revealed(&mut s, &[2]), "once the tool is put down");
    }

    #[test]
    fn several_selected_slide_together() {
        let mut s = row();
        assert!(revealed(&mut s, &[1, 2]));
        assert!((on_screen(&s, 2).x1 - 700.).abs() < 1e-6);
        assert!(on_screen(&s, 1).x0 > 0.);
    }

    #[test]
    fn what_the_window_cuts_off_stays() {
        let mut s = row();
        // half off, just touching and just inside the left edge
        for middle in [2000., 1500., 1400.] {
            s.viewport.center = Point::new(middle, 0.);
            let x0 = on_screen(&s, 0).x0;
            assert!(!revealed(&mut s, &[0]), "{x0}");
        }
        s.viewport.pan_by(Vec2::new(-500., 0.));
        assert!(!revealed(&mut s, &[0]), "out of the window");
    }

    #[test]
    fn selecting_the_plot_or_everything_stays_put() {
        let mut s = small_garden(1152., 750.);
        assert!(!revealed(&mut s, &[0]));
        let mut s = row();
        assert!(!revealed(&mut s, &[0, 1, 2]));
        assert!(!revealed(&mut s, &[]));
    }

    #[test]
    fn a_fitted_plan_is_fitted_again_after_a_slide() {
        let lawn = small_garden(1152., 750.).doc().objects[0].kind.clone();
        let plants = vec![lawn, plant_at(9000., 3000., 1000.)];
        let mut s = EditorState::new(crate::test_util::doc_with(plants), 1152., 750.);
        assert!(revealed(&mut s, &[1]));
        resize(&mut s, 390., 694.);
        let mut fresh = small_garden(390., 694.);
        fresh.fit_to_content();
        assert_eq!(s.viewport, fresh.viewport);
    }

    #[test]
    fn a_door_slides_into_view() {
        let wall = ObjectKind::Wall {
            start: Point::ZERO,
            end: Point::new(10_000., 0.),
            thickness: 300.,
            height: 2500.,
        };
        let mut s = state_with(vec![wall]);
        s.set_part(crate::part::Part::House);
        let wall = s.doc().objects[0].id;
        let door = ObjectKind::Opening {
            on: loma_core::model::WallAnchor { wall, at: 8500. },
            width: 900.,
            kind: loma_core::model::OpeningKind::Door {
                style: loma_core::model::DoorStyle::Single,
                height: 2100.,
                flip_hinge: false,
                flip_side: false,
            },
        };
        let layer = s.doc().layers[0].id;
        let object = Object::new("Door", door, layer);
        s.execute(Command::Insert { object, index: 1 }, 1);
        assert!(revealed(&mut s, &[1]));
        assert!(on_screen(&s, 1).x1 <= 700.001);
    }

    #[test]
    fn a_window_of_no_size_changes_nothing() {
        let mut s = small_garden(1152., 750.);
        let before = s.viewport;
        resize(&mut s, 0., 0.);
        assert_eq!(s.viewport, before);
    }

    #[test]
    fn drawing_goes_on_after_a_resize() {
        use crate::tools::DrawTarget;
        use loma_core::model::AreaType;
        let mut s = small_garden(1152., 750.);
        let bed = ToolKind::Polygon(DrawTarget::Area(AreaType::Bed));
        s.set_tool(bed.clone());
        click(&mut s, Point::new(1000., 1000.), NO);
        click(&mut s, Point::new(4000., 1000.), NO);
        let placed = s.points_placed();
        assert!(placed > 0);
        resize(&mut s, 390., 694.);
        assert_eq!((s.points_placed(), s.tool()), (placed, &bed));
    }

    #[test]
    fn place_and_zone_are_one_undo_step() {
        use loma_core::model::GeoPoint;
        let mut s = state_with(vec![]);
        let sydney = GeoPoint::new(-33.87, 151.21);
        assert!(s.set_place(sydney, Some("Australia/Sydney".into()), 1));
        assert_eq!(s.doc().time_zone.as_deref(), Some("Australia/Sydney"));
        assert!(
            !s.set_place(sydney, Some("Australia/Sydney".into()), 2),
            "nothing new"
        );
        s.undo(3);
        assert_eq!((s.doc().location, s.doc().time_zone.clone()), (None, None));
        s.redo(4);
        // forgetting the place forgets the zone too, in one step
        assert!(s.set_place(None, Some("Australia/Sydney".into()), 5));
        assert_eq!((s.doc().location, s.doc().time_zone.clone()), (None, None));
        s.undo(6);
        assert_eq!(s.doc().time_zone.as_deref(), Some("Australia/Sydney"));
        // a different zone on its own
        assert!(s.set_time_zone(Some("Australia/Brisbane".into()), 7));
        // the clock choice works in Garden mode; the place doesn't
        s.set_mode(Mode::Garden);
        assert!(!s.set_place(None, None, 8));
        assert!(s.set_device_time(true, 9));
        assert!(s.doc().device_time);
    }

    #[test]
    fn set_location_undoes_and_is_locked_in_garden() {
        use loma_core::model::GeoPoint;
        let mut s = state_with(vec![]);
        let here = GeoPoint::new(51.4779, -0.0015);
        assert!(s.set_location(here, 1));
        assert!(
            !s.set_location(
                Some(GeoPoint {
                    lat: 51.481,
                    lon: 0.001
                }),
                2
            ),
            "same once rounded"
        );
        s.undo(3);
        assert_eq!(s.doc().location, None);
        s.set_mode(Mode::Garden);
        assert!(!s.set_location(here, 4));
        assert_eq!(s.doc().location, None);
    }

    #[test]
    fn set_north_is_one_undo_step_and_locked_in_garden() {
        let mut s = state_with(vec![]);
        assert!(s.set_north(30.0, 1));
        assert!(
            !s.set_north(30.0, 2),
            "same value again is not another step"
        );
        assert!(!s.set_north(f64::NAN, 3));
        assert!(!s.set_north(-330.0, 4), "-330 is 30 again");
        assert_eq!(s.doc().north, 30.0);
        s.undo(5);
        assert_eq!(s.doc().north, 0.0);
        s.set_mode(Mode::Garden);
        assert!(!s.set_north(45.0, 6));
        assert_eq!(s.doc().north, 0.0);
    }

    #[test]
    fn prices_and_currency_undo() {
        let mut s = state_with(vec![]);
        s.set_price("area:lawn", Some(3.0), 1);
        s.set_currency(" € ", 2);
        assert_eq!(s.doc().prices.get("area:lawn"), Some(&3.0));
        assert_eq!(s.doc().currency, "€");
        // the same value again is not another undo step
        s.set_price("area:lawn", Some(3.0), 3);
        s.undo(4);
        assert_eq!(s.doc().currency, "");
        s.undo(5);
        assert!(s.doc().prices.is_empty());
        s.redo(6);
        assert_eq!(s.doc().prices.get("area:lawn"), Some(&3.0));
        // bad values are ignored
        s.set_price("area:lawn", Some(f64::NAN), 7);
        s.set_price("area:lawn", Some(-2.0), 8);
        assert_eq!(s.doc().prices.get("area:lawn"), Some(&3.0));
        s.set_price("area:lawn", None, 9);
        assert!(s.doc().prices.is_empty());
    }

    #[test]
    fn click_selects_shift_adds_empty_clears() {
        let mut s = state_with(vec![
            plant_at(1000., 1000., 600.),
            plant_at(5000., 1000., 600.),
        ]);
        let (a, b) = (s.doc().objects[0].id, s.doc().objects[1].id);
        click(&mut s, Point::new(1000., 1000.), NO);
        assert_eq!(s.selection, vec![a]);
        click(&mut s, Point::new(5000., 1000.), SHIFT);
        assert_eq!(s.selection, vec![a, b]);
        click(&mut s, Point::new(9000., 9000.), NO);
        assert!(s.selection.is_empty());
    }

    #[test]
    fn drag_moves_selection_as_one_undo_step() {
        let mut s = state_with(vec![plant_at(1000., 1000., 600.)]);
        s.handle(Input::Down(Point::new(1000., 1000.), NO), 1);
        s.handle(Input::Move(Point::new(1500., 1000.), NO), 2);
        assert!(!s.preview().shapes.is_empty());
        s.handle(Input::Up(Point::new(1500., 1000.), NO), 3);
        assert_eq!(position(&s, 0), Point::new(1500., 1000.));
        assert!(s.undo(4));
        assert_eq!(position(&s, 0), Point::new(1000., 1000.));
        assert!(!s.can_undo());
    }

    #[test]
    fn move_skips_locked_objects() {
        let mut s = state_with(vec![
            plant_at(1000., 1000., 600.),
            plant_at(1300., 1000., 600.),
        ]);
        let mut locked = s.doc().objects[1].clone();
        locked.locked = true;
        s.replace_object(locked, 1).unwrap();
        s.selection = s.doc().objects.iter().map(|o| o.id).collect();
        s.handle(Input::Down(Point::new(1000., 1000.), NO), 2);
        s.handle(Input::Move(Point::new(1000., 2000.), NO), 2);
        s.handle(Input::Up(Point::new(1000., 2000.), NO), 2);
        assert_eq!(position(&s, 1), Point::new(1300., 1000.));
        assert_eq!(position(&s, 0), Point::new(1000., 2000.));
        assert!(s.undo(3));
        assert!(s.undo(3));
        assert!(!s.can_undo()); // move = 1 step, lock = 1 step
    }

    #[test]
    fn marquee_selects_objects_fully_inside() {
        let mut s = state_with(vec![
            plant_at(1000., 1000., 600.),
            plant_at(5000., 5000., 600.),
        ]);
        s.handle(Input::Down(Point::new(0., 0.), NO), 1);
        s.handle(Input::Move(Point::new(2000., 2000.), NO), 1);
        assert!(s.preview().marquee.is_some());
        s.handle(Input::Up(Point::new(2000., 2000.), NO), 1);
        assert_eq!(s.selection, vec![s.doc().objects[0].id]);
    }

    #[test]
    fn delete_duplicate_undo() {
        let mut s = state_with(vec![plant_at(1000., 1000., 600.)]);
        let id = s.doc().objects[0].id;
        s.selection = vec![id];
        s.duplicate_selection(1);
        assert_eq!(s.doc().objects.len(), 2);
        assert_ne!(s.selection, vec![id]);
        assert_eq!(position(&s, 1), Point::new(1500., 1500.));
        s.delete_selection(2);
        assert_eq!(s.doc().objects.len(), 1);
        s.handle(Input::Key(Key::Delete, NO), 3);
        assert_eq!(s.doc().objects.len(), 1); // nothing selected now
        s.selection = vec![id];
        s.handle(Input::Key(Key::Backspace, NO), 4);
        assert!(s.doc().objects.is_empty());
        assert!(s.undo(5));
        assert_eq!(s.doc().objects.len(), 1);
    }

    #[test]
    fn alt_disables_snapping() {
        let s = state_with(vec![]);
        let alt = Modifiers { alt: true, ..NO };
        assert_eq!(
            s.snap_point(Point::new(1530., 1010.), alt, &[]).point,
            Point::new(1530., 1010.)
        );
        assert_eq!(
            s.snap_point(Point::new(1530., 1010.), NO, &[]).point,
            Point::new(1500., 1000.)
        );
    }

    #[test]
    fn undo_drops_stale_selection() {
        let mut s = state_with(vec![]);
        s.set_tool(ToolKind::Plant(builtin_plants()[7].clone()));
        click(&mut s, Point::new(1000., 1000.), NO);
        s.set_tool(ToolKind::Select);
        s.selection = vec![s.doc().objects[0].id];
        s.undo(2);
        assert!(s.selection.is_empty());
    }

    #[test]
    fn locked_object_can_be_selected_but_not_moved() {
        let mut s = state_with(vec![plant_at(1000., 1000., 600.)]);
        let mut o = s.doc().objects[0].clone();
        o.locked = true;
        s.replace_object(o, 1).unwrap();
        click(&mut s, Point::new(1000., 1000.), NO);
        assert_eq!(s.selection, vec![s.doc().objects[0].id]); // so it can be unlocked
        s.handle(Input::Down(Point::new(1000., 1000.), NO), 2);
        s.handle(Input::Move(Point::new(3000., 1000.), NO), 2);
        s.handle(Input::Up(Point::new(3000., 1000.), NO), 2);
        assert_eq!(position(&s, 0), Point::new(1000., 1000.));
    }

    #[test]
    fn move_snaps_the_object_not_the_cursor() {
        let mut s = state_with(vec![plant_at(1000., 1000., 600.)]);
        // grab the plant off-centre, drag ~half a metre right
        s.handle(Input::Down(Point::new(1030., 1010.), NO), 1);
        s.handle(Input::Move(Point::new(1530., 1010.), NO), 1);
        s.handle(Input::Up(Point::new(1530., 1010.), NO), 1);
        assert_eq!(position(&s, 0), Point::new(1500., 1000.));
    }

    #[test]
    fn change_count_tracks_every_document_change() {
        let mut s = state_with(vec![plant_at(1000., 1000., 600.)]);
        let c0 = s.change_count();
        s.selection = vec![s.doc().objects[0].id];
        s.duplicate_selection(1);
        assert_eq!(s.change_count(), c0 + 1);
        let mut o = s.doc().objects[0].clone();
        o.name = "x".into();
        s.replace_object(o, 2).unwrap();
        assert_eq!(s.change_count(), c0 + 2);
        s.undo(3);
        assert_eq!(s.change_count(), c0 + 3);
        s.redo(4);
        assert_eq!(s.change_count(), c0 + 4);
        s.set_units(loma_core::units::UnitSystem::Imperial, 5);
        assert_eq!(s.change_count(), c0 + 5);
        s.set_units(loma_core::units::UnitSystem::Imperial, 6);
        assert_eq!(s.change_count(), c0 + 5); // no-op is not a change
        click(&mut s, Point::new(9000., 9000.), NO);
        assert_eq!(s.change_count(), c0 + 5); // selection only
    }

    #[test]
    fn busy_while_dragging_or_drawing() {
        let mut s = state_with(vec![plant_at(1000., 1000., 600.)]);
        assert!(!s.is_busy());
        s.handle(Input::Down(Point::new(1000., 1000.), NO), 1);
        assert!(s.is_busy());
        s.handle(Input::Up(Point::new(1000., 1000.), NO), 1);
        assert!(!s.is_busy());
        s.set_tool(ToolKind::Polyline(crate::tools::LineTarget::Path {
            width: 900.,
        }));
        click(&mut s, Point::new(0., 0.), NO);
        assert!(s.is_busy());
    }

    #[test]
    fn a_copy_keeps_the_work_and_the_history() {
        let mut s = EditorState::new(Document::new("Back", 0), 1000.0, 700.0);
        s.rename("Front", 1);
        let (old, changes) = (s.doc().id, s.change_count());
        let id = uuid::Uuid::new_v4();
        s.become_copy(id);
        assert_ne!(s.doc().id, old);
        assert_eq!(s.doc().id, id);
        assert_eq!(s.doc().name, "Front (copy)");
        assert_eq!(s.change_count(), changes);
        assert!(s.undo(2));
        assert_eq!(s.doc().id, id);
    }

    #[test]
    fn open_document_resets_history_and_selection() {
        let mut s = state_with(vec![plant_at(1000., 1000., 600.)]);
        s.selection = vec![s.doc().objects[0].id];
        s.duplicate_selection(1);
        let other = Document::new("Other", 5);
        s.open_document(other.clone());
        assert_eq!(s.doc().id, other.id);
        assert!(s.selection.is_empty());
        assert!(!s.can_undo());
        assert!(!s.is_busy());
    }

    #[test]
    fn rename_is_undoable() {
        let mut s = state_with(vec![]);
        let c0 = s.change_count();
        s.rename("Back garden", 1);
        assert_eq!(s.doc().name, "Back garden");
        assert_eq!(s.change_count(), c0 + 1);
        s.rename("   ", 2); // blank names are ignored
        assert_eq!(s.doc().name, "Back garden");
        assert!(s.undo(3));
        assert_eq!(s.doc().name, "g");
    }

    #[test]
    fn new_layers_become_active_and_receive_new_objects() {
        let mut s = state_with(vec![]);
        let first = s.active_layer_id();
        let l2 = s.add_layer(1);
        assert_eq!(s.active_layer_id(), l2);
        assert_eq!(s.doc().layers[1].name, "Layer 2");
        s.set_tool(ToolKind::Plant(builtin_plants()[7].clone()));
        click(&mut s, Point::new(0., 0.), NO);
        assert_eq!(s.doc().objects[0].layer, l2);
        s.set_active_layer(first);
        assert_eq!(s.active_layer_id(), first);
        s.set_active_layer(loma_core::model::LayerId::new()); // unknown: ignored
        assert_eq!(s.active_layer_id(), first);
    }

    #[test]
    fn hidden_or_locked_active_layer_falls_back() {
        let mut s = state_with(vec![]);
        let first = s.active_layer_id();
        let l2 = s.add_layer(1);
        let mut layer = s.doc().layers[1].clone();
        layer.locked = true;
        s.update_layer(layer, 2);
        assert!(s.doc().layers[1].locked);
        assert_eq!(s.active_layer_id(), first);
        assert!(s.undo(3));
        assert_eq!(s.active_layer_id(), l2);
    }

    #[test]
    fn layers_with_objects_cannot_be_deleted() {
        let mut s = state_with(vec![plant_at(0., 0., 600.)]);
        let first = s.doc().layers[0].id;
        assert_eq!(s.delete_layer(first, 1), Err(CommandError::LayerInUse));
        let l2 = s.add_layer(2);
        s.selection = vec![s.doc().objects[0].id];
        s.move_selection_to_layer(l2, 3);
        assert_eq!(s.doc().objects[0].layer, l2);
        s.set_active_layer(first);
        s.delete_layer(first, 4).unwrap();
        assert_eq!(s.active_layer_id(), l2);
        assert_eq!(s.delete_layer(l2, 5), Err(CommandError::LayerInUse));
        assert_eq!(s.doc().layers.len(), 1);
    }

    #[test]
    fn layer_names_stay_unique() {
        let mut s = state_with(vec![]);
        let l2 = s.add_layer(1);
        s.add_layer(2);
        s.delete_layer(l2, 3).unwrap();
        s.add_layer(4);
        let names: Vec<_> = s.doc().layers.iter().map(|l| l.name.clone()).collect();
        assert_eq!(names[1..], ["Layer 3".to_string(), "Layer 2".to_string()]);
    }

    #[test]
    fn reorder_keeps_relative_order_in_one_step() {
        let mut s = state_with(vec![
            plant_at(0., 0., 1.),
            plant_at(10., 0., 1.),
            plant_at(20., 0., 1.),
            plant_at(30., 0., 1.),
        ]);
        let ids: Vec<_> = s.doc().objects.iter().map(|o| o.id).collect();
        let order = |s: &EditorState| s.doc().objects.iter().map(|o| o.id).collect::<Vec<_>>();
        s.selection = vec![ids[0], ids[1]];
        s.reorder_selection(ZOrder::Front, 1);
        assert_eq!(order(&s), vec![ids[2], ids[3], ids[0], ids[1]]);
        s.selection = vec![ids[1]];
        s.reorder_selection(ZOrder::Backward, 2);
        assert_eq!(s.doc().objects[2].id, ids[1]);
        s.selection = vec![ids[2], ids[0]];
        s.reorder_selection(ZOrder::Back, 3);
        assert_eq!(order(&s)[..2], [ids[2], ids[0]]);
        s.reorder_selection(ZOrder::Back, 4); // already there: no change, no undo step
        assert!(s.undo(5));
        assert!(s.undo(5));
        assert!(s.undo(5));
        assert_eq!(order(&s), ids);
        assert!(!s.can_undo());
        s.selection = vec![ids[2]];
        s.reorder_selection(ZOrder::Forward, 6);
        assert_eq!(order(&s), vec![ids[0], ids[1], ids[3], ids[2]]);
    }

    mod smart_guides {
        use super::*;
        use crate::guides::GuideKind;
        use crate::tools::DrawTarget;
        use loma_core::geometry::Shape;
        use loma_core::model::AreaType;

        fn bed_at(x: f64, y: f64, w: f64, h: f64) -> ObjectKind {
            ObjectKind::Area {
                area_type: AreaType::Bed,
                shape: Shape::rect(Point::new(x, y), w, h),
            }
        }

        #[test]
        fn moving_aligns_and_shows_distances() {
            let mut s = state_with(vec![
                bed_at(1000., 0., 2000., 1000.),
                plant_at(1530., 3000., 600.),
            ]);
            s.handle(Input::Down(Point::new(1530., 3000.), NO), 1);
            s.handle(Input::Move(Point::new(1300., 3020.), NO), 1);
            assert!(
                s.preview()
                    .guides
                    .iter()
                    .any(|g| g.kind == GuideKind::Align)
            );
            assert!(
                s.preview()
                    .guides
                    .iter()
                    .any(|g| g.kind == GuideKind::Distance)
            );
            s.handle(Input::Up(Point::new(1300., 3020.), NO), 2);
            assert_eq!(object_bounds(&s.doc().objects[1].kind).x0, 1000.);
            assert!(s.undo(3));
            assert!(!s.can_undo());
        }

        #[test]
        fn alignment_beats_the_grid() {
            // plant left edge would land at 1040 on the grid; the bed's left edge (1000) is within reach
            let mut s = state_with(vec![
                bed_at(1000., 0., 2000., 1000.),
                plant_at(1530., 3000., 600.),
            ]);
            s.handle(Input::Down(Point::new(1530., 3000.), NO), 1);
            s.handle(Input::Move(Point::new(1340., 3000.), NO), 1);
            s.handle(Input::Up(Point::new(1340., 3000.), NO), 2);
            assert_eq!(object_bounds(&s.doc().objects[1].kind).x0, 1000.);
        }

        #[test]
        fn alt_or_the_toggle_turns_guides_off() {
            let mut s = state_with(vec![
                bed_at(1000., 0., 2000., 1000.),
                plant_at(1530., 3000., 600.),
            ]);
            let alt = Modifiers { alt: true, ..NO };
            s.handle(Input::Down(Point::new(1530., 3000.), alt), 1);
            s.handle(Input::Move(Point::new(1340., 3000.), alt), 1);
            assert!(s.preview().guides.is_empty());
            s.handle(Input::Key(Key::Escape, NO), 1);
            s.snap_objects = false;
            s.handle(Input::Down(Point::new(1530., 3000.), NO), 1);
            s.handle(Input::Move(Point::new(1340., 3000.), NO), 1);
            assert!(s.preview().guides.is_empty());
        }

        #[test]
        fn a_vertex_snap_beats_alignment_and_stays_put() {
            let a = bed_at(0., 0., 2000., 1000.);
            let b = bed_at(5000., 3000., 1000., 1000.);
            // a third bed whose left edge (2080) would pull B off A's corner if alignment won
            let c = bed_at(2080., 6000., 500., 500.);
            let mut s = state_with(vec![a, b, c]);
            s.handle(Input::Down(Point::new(5000., 3000.), NO), 1);
            s.handle(Input::Move(Point::new(2030., 1020.), NO), 1);
            let first = s.preview().shapes.clone();
            s.handle(Input::Move(Point::new(2040., 1010.), NO), 1);
            assert_eq!(s.preview().shapes, first);
            s.handle(Input::Up(Point::new(2040., 1010.), NO), 2);
            let bb = object_bounds(&s.doc().objects[1].kind);
            assert_eq!((bb.x0, bb.y0), (2000., 1000.));
        }

        #[test]
        fn guide_lines_follow_where_the_object_lands() {
            // equal spacing on x; on y the grid moves the plant from 523 to 500
            let mut s = state_with(vec![
                bed_at(0., 0., 1000., 1400.),
                bed_at(3000., 0., 1000., 1400.),
                plant_at(5000., 3000., 600.),
            ]);
            s.snap_radius_px = 1.0; // 20 mm: only equal spacing (and the grid) apply
            s.handle(Input::Down(Point::new(5000., 3000.), NO), 1);
            s.handle(Input::Move(Point::new(2010., 523.), NO), 1);
            let equal: Vec<_> = s
                .preview()
                .guides
                .iter()
                .filter(|g| g.kind == GuideKind::Equal)
                .collect();
            assert_eq!(equal.len(), 2);
            assert!(
                equal.iter().all(|g| g.from.y == 500. && g.to.y == 500.),
                "{equal:?}"
            );
        }

        #[test]
        fn polygon_closes_on_the_first_point_even_when_alignment_pulls() {
            let mut s = state_with(vec![bed_at(200., 5000., 1000., 1000.)]); // left edge x = 200
            s.snap_grid = false;
            s.set_tool(ToolKind::Polygon(DrawTarget::Area(AreaType::Bed)));
            for p in [
                Point::new(0., 0.),
                Point::new(3000., 0.),
                Point::new(3000., 3000.),
            ] {
                click(&mut s, p, NO);
            }
            click(&mut s, Point::new(40., 30.), NO); // on the first point
            assert_eq!(s.doc().objects.len(), 2);
            assert!(
                matches!(&s.doc().objects[1].kind, ObjectKind::Area { shape, .. } if shape.vertices().len() == 3)
            );
        }

        #[test]
        fn shift_drawing_drops_stale_guides() {
            let mut s = state_with(vec![bed_at(1000., 0., 2000., 1000.)]);
            s.snap_grid = false;
            s.set_tool(ToolKind::Polygon(DrawTarget::Area(AreaType::Bed)));
            click(&mut s, Point::new(0., 3000.), NO);
            s.handle(Input::Move(Point::new(1050., 3500.), NO), 1);
            assert!(!s.preview().guides.is_empty());
            s.handle(Input::Move(Point::new(1050., 3500.), SHIFT), 1);
            assert!(s.preview().guides.is_empty());
        }

        #[test]
        fn drawing_aligns_the_cursor() {
            let mut s = state_with(vec![bed_at(1000., 0., 2000., 1000.)]);
            s.set_tool(ToolKind::Rect(DrawTarget::Area(AreaType::Bed)));
            s.snap_grid = false;
            s.handle(Input::Move(Point::new(1050., 3000.), NO), 1);
            assert!(!s.preview().guides.is_empty());
            s.handle(Input::Down(Point::new(1050., 3000.), NO), 1);
            s.handle(Input::Move(Point::new(2500., 4000.), NO), 1);
            s.handle(Input::Up(Point::new(2500., 4000.), NO), 1);
            assert_eq!(object_bounds(&s.doc().objects[1].kind).x0, 1000.);
        }
    }

    mod garden {
        use super::*;
        use crate::test_util::lawn_rect;
        use loma_core::geometry::Shape;
        use loma_core::model::{Health, LinearKind, PlantCare};

        fn hedge() -> ObjectKind {
            ObjectKind::Linear {
                kind: LinearKind::Hedge,
                shape: Shape::polyline(&[Point::new(0., 8000.), Point::new(6000., 8000.)], false),
                thickness: 600.,
                height: 1500.,
            }
        }

        fn fence() -> ObjectKind {
            ObjectKind::Linear {
                kind: LinearKind::Fence,
                shape: Shape::polyline(&[Point::new(0., 9500.), Point::new(6000., 9500.)], false),
                thickness: 100.,
                height: 1500.,
            }
        }

        fn care_change(s: &mut EditorState, id: ObjectId, now: i64) {
            let cmd = Command::SetCare {
                id,
                care: Some(PlantCare {
                    health: Health::Sick,
                    ..PlantCare::default()
                }),
            };
            assert!(s.try_execute(cmd, now).is_ok());
        }

        #[test]
        fn garden_mode_never_changes_layout() {
            let mut s = state_with(vec![plant_at(1000., 1000., 600.), lawn_rect()]);
            let plant = s.doc().objects[0].id;
            s.set_mode(Mode::Garden);
            s.garden_tap(Point::new(1000., 1000.), false);
            assert_eq!(s.selection, vec![plant]);
            assert!(s.handles().is_empty(), "no resize or rotate handles");
            let before = s.doc().clone();
            let changes = s.change_count();
            s.handle(Input::Down(Point::new(1000., 1000.), NO), 1);
            s.handle(Input::Move(Point::new(3000., 1000.), NO), 2);
            s.handle(Input::Up(Point::new(3000., 1000.), NO), 3);
            s.handle(Input::Key(Key::Delete, NO), 4);
            s.delete_selection(5);
            s.duplicate_selection(6);
            s.set_tool(ToolKind::Text);
            click(&mut s, Point::new(5000., 5000.), NO);
            s.set_units(UnitSystem::Imperial, 7);
            let mut moved = s.doc().objects[0].clone();
            moved.name = "renamed".into();
            assert!(s.replace_object(moved, 10).is_err());
            // even a direct layout command is refused
            assert!(s.try_execute(Command::Delete { id: plant }, 11).is_err());
            assert_eq!(s.doc(), &before);
            assert_eq!(s.change_count(), changes);
            assert_eq!(s.tool(), &ToolKind::Select);
        }

        #[test]
        fn garden_undo_stops_at_layout() {
            let mut s = state_with(vec![plant_at(1000., 1000., 600.)]);
            let id = s.doc().objects[0].id;
            s.handle(Input::Down(Point::new(1000., 1000.), NO), 1);
            s.handle(Input::Move(Point::new(1500., 1000.), NO), 2);
            s.handle(Input::Up(Point::new(1500., 1000.), NO), 3);
            assert_eq!(position(&s, 0), Point::new(1500., 1000.));
            s.set_mode(Mode::Garden);
            care_change(&mut s, id, 4);
            assert!(s.can_undo());
            assert!(s.undo(5));
            assert!(s.doc().care.is_empty());
            assert!(!s.can_undo());
            assert!(!s.undo(6));
            assert_eq!(position(&s, 0), Point::new(1500., 1000.));
            assert!(s.can_redo());
            assert!(s.redo(7));
            assert!(!s.doc().care.is_empty());
            s.set_mode(Mode::Design);
            assert!(s.undo(8));
            assert!(s.undo(9));
            assert_eq!(position(&s, 0), Point::new(1000., 1000.));
            // the next redo is the move: not offered in Garden mode
            s.set_mode(Mode::Garden);
            assert!(!s.can_redo());
            assert!(!s.redo(10));
            assert_eq!(position(&s, 0), Point::new(1000., 1000.));
        }

        #[test]
        fn taps_pick_plants_and_hedges() {
            let mut s = state_with(vec![
                lawn_rect(),
                plant_at(1000., 1000., 600.),
                hedge(),
                fence(),
                plant_at(9000., 1000., 600.),
                plant_at(12000., 1000., 600.),
            ]);
            let ids: Vec<ObjectId> = s.doc().objects.iter().map(|o| o.id).collect();
            s.set_mode(Mode::Garden);
            s.garden_tap(Point::new(1000., 1000.), false);
            assert_eq!(s.selection, vec![ids[1]]);
            s.garden_tap(Point::new(3000., 8000.), false);
            assert_eq!(s.selection, vec![ids[2]]);
            s.garden_tap(Point::new(1000., 1000.), true);
            assert_eq!(s.selection, vec![ids[2], ids[1]]);
            s.garden_tap(Point::new(3000., 8000.), true);
            assert_eq!(s.selection, vec![ids[1]]);
            // a lawn, a fence or empty ground clears
            s.garden_tap(Point::new(3000., 2000.), false);
            assert!(s.selection.is_empty());
            s.garden_tap(Point::new(1000., 1000.), false);
            s.garden_tap(Point::new(3000., 9500.), false);
            assert!(s.selection.is_empty());
            // an additive tap on nothing keeps the selection
            s.garden_tap(Point::new(1000., 1000.), false);
            s.garden_tap(Point::new(30000., 30000.), true);
            assert_eq!(s.selection, vec![ids[1]]);
            // locked objects and locked layers can be tapped, hidden layers can't
            let layer = s.doc().layers[0].id;
            let mut locked = s.doc().objects[4].clone();
            locked.locked = true;
            s.set_mode(Mode::Design);
            s.replace_object(locked, 1).unwrap();
            let hidden = loma_core::model::Layer {
                id: loma_core::model::LayerId::new(),
                name: "hidden".into(),
                visible: false,
                locked: false,
            };
            s.try_execute(
                Command::UpsertLayer {
                    layer: hidden.clone(),
                },
                2,
            )
            .unwrap();
            let mut on_hidden = s.doc().objects[5].clone();
            on_hidden.layer = hidden.id;
            s.replace_object(on_hidden, 3).unwrap();
            let mut lay = s.doc().layer(layer).unwrap().clone();
            lay.locked = true;
            s.try_execute(Command::UpsertLayer { layer: lay }, 4)
                .unwrap();
            s.set_mode(Mode::Garden);
            s.garden_tap(Point::new(9000., 1000.), false);
            assert_eq!(s.selection, vec![ids[4]]);
            s.garden_tap(Point::new(12000., 1000.), false);
            assert!(s.selection.is_empty());
            // taps do nothing in Design mode
            s.set_mode(Mode::Design);
            s.garden_tap(Point::new(9000., 1000.), false);
            assert!(s.selection.is_empty());
        }

        #[test]
        fn entering_garden_drops_layout_selection() {
            let mut s = state_with(vec![lawn_rect(), plant_at(9000., 1000., 600.)]);
            let ids: Vec<ObjectId> = s.doc().objects.iter().map(|o| o.id).collect();
            s.selection = ids.clone();
            s.set_mode(Mode::Garden);
            assert_eq!(s.selection, vec![ids[1]]);
            assert_eq!(s.mode(), Mode::Garden);
            // a half-drawn polygon is cancelled
            s.set_mode(Mode::Design);
            s.set_tool(ToolKind::Polygon(crate::tools::DrawTarget::Area(
                loma_core::model::AreaType::Bed,
            )));
            click(&mut s, Point::new(0., 0.), NO);
            click(&mut s, Point::new(1000., 0.), NO);
            assert_eq!(s.points_placed(), 2);
            s.set_mode(Mode::Garden);
            assert_eq!(s.points_placed(), 0);
            assert_eq!(s.tool(), &ToolKind::Select);
        }
    }
}
