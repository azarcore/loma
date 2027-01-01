//! Properties of the selected object.

use leptos::prelude::*;
use loma_core::geometry::SegmentKind;
use loma_core::model::{
    AreaType, Covering, Document, DoorStyle, FloorFinish, LinearKind, Object, ObjectId, ObjectKind,
    OpeningKind, RoofStyle, StairStyle, TurnSide,
};
use loma_core::units::UnitSystem;
use loma_editor::inspector::{
    EdgeRow, Field, FieldError, apply_corner_angle, apply_edge_length, apply_field,
    apply_segment_kind, edge_rows, field_hint, field_value, flipped, inspector_fields, measures,
    room_open, with_door_style, with_floor,
};
use loma_editor::layers::{Align, ZOrder};
use loma_editor::roofs::{RoofChange, fact_lines};
use loma_editor::stairs::{Facts, facts};
use loma_editor::state::EditorState;
use loma_editor::strings::{EN, category_label, door_style_label, floor_label, kind_label};
use loma_editor::tool_list::ToolId;

use crate::app::now;
use crate::icons::{Icon, icon, tool_icon};
use crate::plan_art::plant_swatch;

fn field_label(f: Field) -> &'static str {
    match f {
        Field::Name => EN.field_name,
        Field::Width => EN.field_width,
        Field::Length => EN.measure_length,
        Field::Thickness => EN.field_thickness,
        Field::Height => EN.field_height,
        Field::Spread => EN.field_spread,
        Field::Text => EN.field_text,
        Field::Depth => EN.field_depth,
        Field::Sill => EN.field_sill,
        Field::Head => EN.field_head,
        Field::Rotation => EN.field_rotation,
        Field::Going => EN.field_going,
        Field::Steps => EN.field_steps,
        Field::TurnAfter => EN.field_turn_after,
        Field::Pitch => EN.field_pitch,
        Field::Overhang => EN.field_overhang,
    }
}

const AREA_TYPES: [AreaType; 6] = [
    AreaType::Bed,
    AreaType::Lawn,
    AreaType::Paving,
    AreaType::Gravel,
    AreaType::Water,
    AreaType::Other,
];

fn area_type_key(t: AreaType) -> &'static str {
    match t {
        AreaType::Bed => "bed",
        AreaType::Lawn => "lawn",
        AreaType::Paving => "paving",
        AreaType::Gravel => "gravel",
        AreaType::Water => "water",
        AreaType::Other => "other",
    }
}

fn commit(state: RwSignal<EditorState>, before: &Object, after: Object) {
    let _ = try_commit_object(state, before, after);
}

/// Replace the object; false if the editor refused (e.g. a door too wide for its wall).
fn try_commit_object(state: RwSignal<EditorState>, before: &Object, after: Object) -> bool {
    if &after == before {
        return true;
    }
    let mut ok = true;
    state.update(|s| ok = s.replace_object(after, now()).is_ok());
    ok
}

/// One text field. Invalid input shows a message and changes nothing. While it
/// is empty it shows its `hint`.
#[component]
fn FieldInput(
    object: Object,
    field: Field,
    units: UnitSystem,
    #[prop(into)] hint: Option<String>,
) -> impl IntoView {
    let state = expect_context::<RwSignal<EditorState>>();
    let initial = field_value(&object, field, units);
    let text = RwSignal::new(initial.clone());
    let error = RwSignal::new(None::<&'static str>);
    let object = StoredValue::new(object);
    let try_commit = move || {
        // The panel may already be gone (selection changed); then there is nothing to do.
        let (Some(input), Some(before)) = (text.try_get_untracked(), object.try_get_value()) else {
            return;
        };
        match apply_field(&before, field, &input, units) {
            Ok(after) => {
                if try_commit_object(state, &before, after) {
                    error.set(None);
                } else {
                    error.set(Some(EN.err_too_wide));
                }
            }
            Err(e) => error.set(Some(e.message(&EN))),
        }
    };
    let id = format!("field-{field:?}");
    view! {
        <div class="field">
            <label for=id.clone()>{field_label(field)}</label>
            <input type="text" id=id placeholder=hint prop:value=move || text.get() class:invalid=move || error.get().is_some()
                on:input=move |e| text.set(event_target_value(&e))
                on:keydown=move |e: leptos::ev::KeyboardEvent| match e.key().as_str() {
                    "Enter" => try_commit(),
                    "Escape" => {
                        text.set(initial.clone());
                        error.set(None);
                    }
                    _ => {}
                }
                on:blur=move |_| try_commit() />
            {move || error.get().map(|m| view! { <span class="error">{m}</span> })}
        </div>
    }
}

/// A small text box for one edge's length or one corner's angle. Invalid
/// input shows a message and changes nothing.
#[component]
fn EdgeField(
    object: Object,
    value: String,
    label: String,
    apply: Callback<(Object, String), Result<Object, FieldError>>,
) -> impl IntoView {
    let state = expect_context::<RwSignal<EditorState>>();
    let text = RwSignal::new(value.clone());
    let error = RwSignal::new(None::<&'static str>);
    let object = StoredValue::new(object);
    let try_commit = move || {
        let (Some(input), Some(before)) = (text.try_get_untracked(), object.try_get_value()) else {
            return;
        };
        match apply.run((before.clone(), input)) {
            Ok(after) => {
                error.set(None);
                commit(state, &before, after);
            }
            Err(e) => error.set(Some(e.message(&EN))),
        }
    };
    view! {
        <span class="edge-cell">
            <input type="text" aria-label=label prop:value=move || text.get()
                class:invalid=move || error.get().is_some()
                on:input=move |e| text.set(event_target_value(&e))
                on:keydown=move |e: leptos::ev::KeyboardEvent| match e.key().as_str() {
                    "Enter" => try_commit(),
                    "Escape" => {
                        text.set(value.clone());
                        error.set(None);
                    }
                    _ => {}
                }
                on:blur=move |_| try_commit() />
            {move || error.get().map(|m| view! { <span class="error">{m}</span> })}
        </span>
    }
}

fn segment_key(k: SegmentKind) -> &'static str {
    match k {
        SegmentKind::Line => "line",
        SegmentKind::Arc => "arc",
        SegmentKind::Cubic => "curve",
    }
}

/// Every edge of the outline: its length, whether it is straight, an arc or a
/// curve, and the corner angle after it.
fn edges_section(object: &Object, units: UnitSystem) -> Option<impl IntoView + use<>> {
    let rows = edge_rows(object, units);
    if rows.is_empty() {
        return None;
    }
    let state = expect_context::<RwSignal<EditorState>>();
    let closed = loma_editor::objects::kind_shape(&object.kind).is_some_and(|s| s.closed);
    let count = rows.len();
    let views = rows
        .into_iter()
        .map(|EdgeRow { index, length, kind, angle }| {
            let n = index + 1;
            let length_view = if kind == SegmentKind::Line {
                let apply = Callback::new(move |(o, t): (Object, String)| apply_edge_length(&o, index, &t, units));
                view! { <EdgeField object=object.clone() value=length label=format!("{} {n}", EN.edge) apply=apply /> }.into_any()
            } else {
                view! { <span class="edge-cell edge-static">{length}</span> }.into_any()
            };
            let obj = object.clone();
            let kinds = [(SegmentKind::Line, EN.straight), (SegmentKind::Arc, EN.arc), (SegmentKind::Cubic, EN.curve)]
                .into_iter()
                .map(|(k, label)| view! { <option value=segment_key(k) selected=k == kind>{label}</option> })
                .collect_view();
            let kind_view = view! {
                <select class="edge-kind" aria-label=format!("{} {n}", EN.edge) on:change=move |e| {
                    let key = event_target_value(&e);
                    let to = [SegmentKind::Line, SegmentKind::Arc, SegmentKind::Cubic]
                        .into_iter()
                        .find(|k| segment_key(*k) == key);
                    if let Some(to) = to
                        && let Ok(after) = apply_segment_kind(&obj, index, to)
                    {
                        commit(state, &obj, after);
                    }
                }>{kinds}</select>
            };
            let vertex = if closed { (index + 1) % count.max(1) } else { index + 1 };
            let angle_view = angle.map(|a| {
                let apply = Callback::new(move |(o, t): (Object, String)| apply_corner_angle(&o, vertex, &t));
                view! { <EdgeField object=object.clone() value=a label=format!("{} {}", EN.corner, n) apply=apply /> }
            });
            view! {
                <div class="edge-row">
                    <span class="edge-num">{n}</span>
                    {length_view}
                    {kind_view}
                    {angle_view}
                </div>
            }
        })
        .collect_view();
    Some(view! {
        <section class="inspector-section">
            <h3>{EN.edges}</h3>
            <div class="edge-head"><span></span><span>{EN.measure_length}</span><span>{EN.field_type}</span><span>{EN.corner}</span></div>
            {views}
        </section>
    })
}

/// A room's floor finish (and whether its walls still enclose it); a door's
/// style and which way it opens.
fn house_controls(object: &Object) -> Option<AnyView> {
    let state = expect_context::<RwSignal<EditorState>>();
    let obj = object.clone();
    match &object.kind {
        ObjectKind::Room { floor, seed, .. } => {
            let current = *floor;
            let options = FloorFinish::ALL
                .iter()
                .map(|f| view! { <option value=floor_label(&EN, *f) selected=*f == current>{floor_label(&EN, *f)}</option> })
                .collect_view();
            let follows = seed.is_some();
            let changes = Memo::new(move |_| state.with(|s| s.change_count()));
            let probe = obj.clone();
            let open = Memo::new(move |_| {
                changes.get();
                follows
                    && state.with_untracked(|s| {
                        s.doc()
                            .object(probe.id)
                            .is_some_and(|o| room_open(s.doc(), o))
                    })
            });
            Some(view! {
                <div class="tiles">
                    <div class="field wide">
                        <label for="field-floor">{EN.field_floor}</label>
                        <select id="field-floor" on:change=move |e| {
                            let v = event_target_value(&e);
                            if let Some(f) = FloorFinish::ALL.iter().find(|f| floor_label(&EN, **f) == v) {
                                commit(state, &obj, with_floor(&obj, *f));
                            }
                        }>{options}</select>
                    </div>
                </div>
                <Show when=move || open.get()>
                    <p class="room-open" role="status">{EN.room_open}</p>
                </Show>
            }
            .into_any())
        }
        ObjectKind::Opening {
            kind: OpeningKind::Door { style, .. },
            ..
        } => {
            let current = *style;
            let styles = [DoorStyle::Single, DoorStyle::Double, DoorStyle::Sliding];
            let options = styles
                .iter()
                .map(|d| view! { <option value=door_style_label(&EN, *d) selected=*d == current>{door_style_label(&EN, *d)}</option> })
                .collect_view();
            let (a, b) = (obj.clone(), obj.clone());
            Some(view! {
                <div class="tiles">
                    <div class="field wide">
                        <label for="field-style">{EN.field_style}</label>
                        <select id="field-style" on:change=move |e| {
                            let v = event_target_value(&e);
                            if let Some(d) = styles.iter().find(|d| door_style_label(&EN, **d) == v) {
                                commit(state, &obj, with_door_style(&obj, *d));
                            }
                        }>{options}</select>
                    </div>
                </div>
                <div class="flip-row">
                    <button class="chip" on:click=move |_| commit(state, &a, flipped(&a, false))>{EN.flip_hinge}</button>
                    <button class="chip" on:click=move |_| commit(state, &b, flipped(&b, true))>{EN.flip_side}</button>
                </div>
            }
            .into_any())
        }
        ObjectKind::Stairs { style, turn, .. } => Some(stairs_controls(obj.id, *style, *turn)),
        ObjectKind::Roof { .. } => Some(view! { <RoofControls /> }.into_any()),
        ObjectKind::Sensor { .. } => {
            let o = object.clone();
            Some(view! { <crate::devices::SensorPanel object=o /> }.into_any())
        }
        _ => None,
    }
}

/// The shape of stairs, and which way they turn.
fn stairs_controls(id: ObjectId, style: StairStyle, turn: TurnSide) -> AnyView {
    let state = expect_context::<RwSignal<EditorState>>();
    let set = move |style, turn| state.update(|s| s.set_stairs(id, style, turn, now()));
    let shapes = [
        (StairStyle::Straight, EN.stairs_straight),
        (StairStyle::L, EN.stairs_l),
        (StairStyle::U, EN.stairs_u),
    ];
    let shapes = shapes.map(|(s, label)| {
        view! {
            <button type="button" aria-pressed=(s == style).to_string()
                on:click=move |_| set(s, turn)>{label}</button>
        }
    });
    let turns = (style != StairStyle::Straight).then(|| {
        let turns = [
            (TurnSide::Left, EN.stairs_left),
            (TurnSide::Right, EN.stairs_right),
        ];
        let turns = turns.map(|(t, label)| {
            view! {
                <button type="button" aria-pressed=(t == turn).to_string()
                    on:click=move |_| set(style, t)>{label}</button>
            }
        });
        view! {
            <div class="segmented" role="group" aria-label=EN.stairs_turn>{turns.collect_view()}</div>
        }
    });
    view! {
        <div class="stairs-shape">
            <div class="segmented" role="group" aria-label=EN.stairs_shape>{shapes.collect_view()}</div>
            {turns}
        </div>
    }
    .into_any()
}

/// The shape and covering of the roofs picked, which way they lie, and how
/// high and large they are.
#[component]
fn RoofControls() -> impl IntoView {
    let state = expect_context::<RwSignal<EditorState>>();
    // (ids, the shape and covering they share, whether all are flat, facts)
    let picked = Memo::new(move |_| {
        state.with(|s| {
            let roofs = s.selected_roofs()?;
            let ids: Vec<ObjectId> = roofs.iter().map(|o| o.id).collect();
            let of = |o: &Object| match o.kind {
                ObjectKind::Roof {
                    style, covering, ..
                } => Some((style, covering)),
                _ => None,
            };
            let all: Vec<_> = roofs.iter().filter_map(|o| of(o)).collect();
            let (style, covering) = *all.first()?;
            let style = all.iter().all(|a| a.0 == style).then_some(style);
            let covering = all.iter().all(|a| a.1 == covering).then_some(covering);
            let flat = all.iter().all(|a| a.0 == RoofStyle::Flat);
            let facts = fact_lines(s.doc(), &ids);
            Some((ids, style, covering, flat, facts))
        })
    });
    move || {
        let (ids, style, covering, flat, facts) = picked.get()?;
        let ids = StoredValue::new(ids);
        let change =
            move |to: RoofChange| state.update(|s| s.set_roofs(&ids.get_value(), to, now()));
        let shapes = [
            (RoofStyle::Gable, EN.roof_gable),
            (RoofStyle::Hip, EN.roof_hip),
            (RoofStyle::Slope, EN.roof_slope),
            (RoofStyle::Flat, EN.roof_flat),
        ];
        let shapes = shapes.map(|(to, label)| {
            view! {
                <button type="button" aria-pressed=(style == Some(to)).to_string()
                    on:click=move |_| change(RoofChange::Style(to))>{label}</button>
            }
        });
        let coverings = [
            (Covering::Tiles, EN.roof_tiles),
            (Covering::Slate, EN.roof_slate),
            (Covering::Metal, EN.roof_metal),
            (Covering::Felt, EN.roof_felt),
        ];
        let coverings = coverings.map(|(to, label)| {
            let falls_off = flat && matches!(to, Covering::Tiles | Covering::Slate);
            view! {
                <button type="button" aria-pressed=(covering == Some(to)).to_string() disabled=falls_off
                    on:click=move |_| change(RoofChange::Covering(to))>{label}</button>
            }
        });
        Some(view! {
            <div class="roof-shape">
                <div class="segmented" role="group" aria-label=EN.roof_shape>{shapes.collect_view()}</div>
                <div class="segmented" role="group" aria-label=EN.roof_covering>{coverings.collect_view()}</div>
                {(!flat).then(|| view! {
                    <button type="button" class="chip" on:click=move |_| change(RoofChange::TurnRidge)>{EN.roof_turn}</button>
                })}
            </div>
            {facts.map(|l| view! { <p class="roof-fact">{l}</p> }).collect_view()}
        })
    }
}

/// Stacking order, alignment (two or more objects) and which layer the selection is on.
#[component]
fn Arrange(count: usize) -> impl IntoView {
    let state = expect_context::<RwSignal<EditorState>>();
    let z = move |to: ZOrder| state.update(|s| s.reorder_selection(to, now()));
    let al = move |how: Align| state.update(|s| s.align_selection(how, now()));
    let btn = |label: &'static str, ic: Icon, on: Box<dyn Fn() + Send + Sync>| {
        view! { <button class="icon-btn" data-tip=label aria-label=label on:click=move |_| on()>{icon(ic)}</button> }
    };
    let order = view! {
        <div class="icon-row">
            {btn(EN.bring_front, Icon::Front, Box::new(move || z(ZOrder::Front)))}
            {btn(EN.forward, Icon::Forward, Box::new(move || z(ZOrder::Forward)))}
            {btn(EN.backward, Icon::Backward, Box::new(move || z(ZOrder::Backward)))}
            {btn(EN.send_back, Icon::Back, Box::new(move || z(ZOrder::Back)))}
        </div>
    };
    let align = (count >= 2).then(|| {
        view! {
            <h3>{EN.align}</h3>
            <div class="icon-row">
                {btn(EN.align_left, Icon::AlignLeft, Box::new(move || al(Align::Left)))}
                {btn(EN.align_center_x, Icon::AlignCenterX, Box::new(move || al(Align::CenterX)))}
                {btn(EN.align_right, Icon::AlignRight, Box::new(move || al(Align::Right)))}
                {btn(EN.align_top, Icon::AlignTop, Box::new(move || al(Align::Top)))}
                {btn(EN.align_center_y, Icon::AlignCenterY, Box::new(move || al(Align::CenterY)))}
                {btn(EN.align_bottom, Icon::AlignBottom, Box::new(move || al(Align::Bottom)))}
            </div>
        }
    });
    let layers = Memo::new(move |_| {
        state.with(|s| {
            let current = s
                .selection
                .first()
                .and_then(|id| s.doc().object(*id))
                .map(|o| o.layer);
            let all: Vec<_> = s
                .doc()
                .layers
                .iter()
                .map(|l| (l.id, l.name.clone()))
                .collect();
            (all, current)
        })
    });
    let layer_select = move || {
        let (all, current) = layers.get();
        (all.len() > 1).then(|| {
            let options = all
                .iter()
                .map(|(id, name)| view! { <option value=id.0.to_string() selected=Some(*id) == current>{name.clone()}</option> })
                .collect_view();
            view! {
                <label class="layer-pick">
                    <span>{EN.move_to_layer}</span>
                    <select on:change=move |e| {
                        let v = event_target_value(&e);
                        if let Some((id, _)) = all.iter().find(|(id, _)| id.0.to_string() == v) {
                            let id = *id;
                            state.update(|s| s.move_selection_to_layer(id, now()));
                        }
                    }>{options}</select>
                </label>
            }
        })
    };
    view! {
        <section class="inspector-section">
            <h3>{EN.arrange}</h3>
            {order}
            {align}
            {layer_select}
        </section>
    }
}

/// The tool that draws this kind of thing; its picture stands for it.
fn drawn_with(kind: &ObjectKind) -> Option<ToolId> {
    Some(match kind {
        ObjectKind::PlotBoundary { .. } => ToolId::Plot,
        ObjectKind::Area { area_type, .. } => match area_type {
            AreaType::Bed => ToolId::Bed,
            AreaType::Lawn => ToolId::Lawn,
            AreaType::Paving => ToolId::Paving,
            AreaType::Gravel => ToolId::Gravel,
            AreaType::Water => ToolId::Water,
            AreaType::Other => return None,
        },
        ObjectKind::Path { .. } => ToolId::Path,
        ObjectKind::Linear { kind, .. } => match kind {
            LinearKind::Fence => ToolId::Fence,
            LinearKind::Wall => ToolId::Wall,
            LinearKind::Hedge => ToolId::Hedge,
        },
        ObjectKind::Structure { .. } => ToolId::Structure,
        ObjectKind::Plant { .. } => ToolId::Plant,
        ObjectKind::Label { .. } => ToolId::Text,
        ObjectKind::Dimension { .. } => ToolId::Dimension,
        ObjectKind::Wall { .. } => ToolId::HouseWall,
        ObjectKind::Opening { kind, .. } => match kind {
            OpeningKind::Door { .. } => ToolId::Door,
            OpeningKind::Window { .. } => ToolId::Window,
        },
        ObjectKind::Room { .. } => ToolId::Room,
        ObjectKind::Furniture { .. } => ToolId::Furniture,
        ObjectKind::Stairs { .. } => ToolId::Stairs,
        ObjectKind::Roof { .. } => ToolId::Roof,
        ObjectKind::Sensor { .. } => return None,
    })
}

/// Small picture beside the name: the plant itself, or what it is drawn with.
fn hero(object: &Object) -> AnyView {
    match &object.kind {
        ObjectKind::Plant {
            symbol,
            category,
            catalog_id,
            ..
        } => {
            let flower = loma_editor::catalog::flower_colour(catalog_id.as_deref(), *category);
            view! { <div class="hero hero-plant">{plant_swatch(*symbol, *category, flower)}</div> }
                .into_any()
        }
        ObjectKind::Sensor { .. } => view! { <div class="hero hero-sensor"></div> }.into_any(),
        kind => view! { <div class="hero">{drawn_with(kind).map(tool_icon)}</div> }.into_any(),
    }
}

/// What the panel says about an object that depends on the design around it.
#[derive(Clone, PartialEq)]
struct About {
    measures: Vec<(&'static str, String)>,
    hints: Vec<(Field, String)>,
    stairs: Facts,
}

impl About {
    fn new(doc: &Document, o: &Object) -> About {
        About {
            measures: measures(doc, o, doc.units),
            hints: [Field::Steps, Field::TurnAfter]
                .into_iter()
                .filter_map(|f| Some((f, field_hint(doc, o, f)?)))
                .collect(),
            stairs: facts(doc, o),
        }
    }
}

#[component]
fn ObjectPanel(object: Object, units: UnitSystem, about: About) -> impl IntoView {
    let state = expect_context::<RwSignal<EditorState>>();
    let subtitle = match &object.kind {
        ObjectKind::Plant { category, .. } => format!(
            "{} · {}",
            kind_label(&EN, &object.kind),
            category_label(&EN, *category)
        ),
        kind => kind_label(&EN, kind).to_string(),
    };
    let fields = inspector_fields(&object.kind);
    let name_field = fields
        .iter()
        .find(|f| **f == Field::Name)
        .map(|f| view! { <FieldInput object=object.clone() field=*f units=units hint=None /> });
    // a thing still called after its kind says so once
    let subtitle = (name_field.is_none() || object.name != subtitle).then_some(subtitle);
    let tiles = fields
        .into_iter()
        .filter(|f| *f != Field::Name)
        .map(|f| {
            let hint = about
                .hints
                .iter()
                .find(|(h, _)| *h == f)
                .map(|(_, n)| n.clone());
            view! { <FieldInput object=object.clone() field=f units=units hint=hint /> }
        })
        .collect_view();
    let Facts { lines, steep } = about.stairs;
    let stairs = (lines.into_iter())
        .map(|l| view! { <p class="stairs-fact">{l}</p> })
        .collect_view();
    // said aloud by the panel's own status line
    let steep = steep.map(|l| view! { <p class="stairs-fact steep">{l}</p> });
    let stats = about
        .measures
        .into_iter()
        .map(|(label, value)| {
            view! {
                <div class="stat">
                    <span class="stat-label">{label}</span>
                    <span class="stat-value">{value}</span>
                </div>
            }
        })
        .collect_view();
    let area_select = match object.kind {
        ObjectKind::Area { area_type, .. } => {
            let obj = object.clone();
            let options = AREA_TYPES
                .iter()
                .map(|t| {
                    let label = kind_label(
                        &EN,
                        &ObjectKind::Area { area_type: *t, shape: loma_core::geometry::Shape::polyline(&[], true) },
                    );
                    view! { <option value=area_type_key(*t) selected=*t == area_type>{label}</option> }
                })
                .collect_view();
            Some(view! {
                <div class="field wide">
                    <label for="field-type">{EN.field_type}</label>
                    <select id="field-type" on:change=move |e| {
                        let key = event_target_value(&e);
                        if let Some(t) = AREA_TYPES.iter().find(|t| area_type_key(**t) == key) {
                            let mut after = obj.clone();
                            if let ObjectKind::Area { area_type, .. } = &mut after.kind {
                                *area_type = *t;
                            }
                            commit(state, &obj, after);
                        }
                    }>{options}</select>
                </div>
            })
        }
        _ => None,
    };
    let house = house_controls(&object);
    let edges = edges_section(&object, units);
    let locked = object.locked;
    let obj = object.clone();
    view! {
        <header class="panel-title">
            {hero(&object)}
            <div>
                <div class="name-row">{name_field}</div>
                {subtitle.map(|t| view! { <p class="subtitle">{t}</p> })}
            </div>
        </header>
        <div class="tiles">{tiles}{stats}{area_select}</div>
        {house}
        {stairs}
        {steep}
        {edges}
        <Arrange count=1 />
        <label class="lock">
            <input type="checkbox" checked=locked on:change=move |e| {
                let mut after = obj.clone();
                after.locked = event_target_checked(&e);
                commit(state, &obj, after);
            } />
            {EN.field_locked}
        </label>
        <SelectionActions />
    }
}

/// A size of several walls or roofs at once; empty when they differ.
#[component]
fn SharedField(
    field: Field,
    value: String,
    /// Sets it on all of them.
    edit: fn(&mut EditorState, Field, &str, i64) -> Result<(), FieldError>,
) -> impl IntoView {
    let state = expect_context::<RwSignal<EditorState>>();
    let initial = StoredValue::new(value.clone());
    let text = RwSignal::new(value);
    let error = RwSignal::new(None::<&'static str>);
    let try_commit = move || {
        let (Some(input), Some(before)) = (text.try_get_untracked(), initial.try_get_value())
        else {
            return;
        };
        if input.trim() == before {
            error.set(None);
            return;
        }
        let mut result = Ok(());
        state.update(|s| result = edit(s, field, &input, now()));
        // the panel is drawn anew after a change
        if let Err(e) = result {
            error.set(Some(e.message(&EN)));
        }
    };
    let id = format!("shared-{field:?}");
    view! {
        <div class="field">
            <label for=id.clone()>{field_label(field)}</label>
            <input type="text" id=id placeholder=EN.mixed prop:value=move || text.get()
                class:invalid=move || error.get().is_some()
                on:input=move |e| text.set(event_target_value(&e))
                on:keydown=move |e: leptos::ev::KeyboardEvent| match e.key().as_str() {
                    "Enter" => try_commit(),
                    "Escape" => {
                        text.set(initial.get_value());
                        error.set(None);
                    }
                    _ => {}
                }
                on:blur=move |_| try_commit() />
            {move || error.get().map(|m| view! { <span class="error">{m}</span> })}
        </div>
    }
}

/// What several selected walls share: thickness, height and the lock.
#[component]
fn SharedWalls() -> impl IntoView {
    let state = expect_context::<RwSignal<EditorState>>();
    let shared = Memo::new(move |_| {
        state.with(|s| {
            Some((
                // other walls picked: start the boxes afresh
                s.selection.clone(),
                s.shared_wall_value(Field::Thickness)?,
                s.shared_wall_value(Field::Height)?,
                s.walls_locked()?,
            ))
        })
    });
    move || {
        shared.get().map(|(_, thickness, height, locked)| {
            view! {
                <div class="tiles shared-walls">
                    <SharedField field=Field::Thickness value=thickness edit=EditorState::edit_walls />
                    <SharedField field=Field::Height value=height edit=EditorState::edit_walls />
                </div>
                <label class="lock">
                    <input type="checkbox" checked=locked on:change=move |e| {
                        let on = event_target_checked(&e);
                        state.update(|s| s.lock_walls(on, now()));
                    } />
                    {EN.field_locked}
                </label>
            }
        })
    }
}

/// What several selected roofs share.
#[component]
fn SharedRoofs() -> impl IntoView {
    let state = expect_context::<RwSignal<EditorState>>();
    let shared = Memo::new(move |_| {
        state.with(|s| {
            Some((
                // other roofs picked: start the boxes afresh
                s.selected_roofs()?.iter().map(|o| o.id).collect::<Vec<_>>(),
                s.shared_roof_value(Field::Pitch),
                s.shared_roof_value(Field::Overhang)?,
            ))
        })
    });
    move || {
        shared.get().map(|(_, pitch, overhang)| {
            let pitch = pitch.map(|v| {
                view! { <SharedField field=Field::Pitch value=v edit=EditorState::edit_roofs /> }
            });
            view! {
                <div class="tiles shared-walls">
                    {pitch}
                    <SharedField field=Field::Overhang value=overhang edit=EditorState::edit_roofs />
                </div>
                <RoofControls />
            }
        })
    }
}

/// What can be done with everything selected.
#[component]
fn SelectionActions() -> impl IntoView {
    let state = expect_context::<RwSignal<EditorState>>();
    view! {
        <div class="selection-actions">
            <button on:click=move |_| state.update(|s| s.duplicate_selection(now()))>
                {icon(Icon::Duplicate)}{EN.duplicate}
            </button>
            <button on:click=move |_| state.update(|s| s.delete_selection(now()))>
                {icon(Icon::Delete)}{EN.delete}
            </button>
        </div>
    }
}

#[component]
pub fn Inspector() -> impl IntoView {
    let state = expect_context::<RwSignal<EditorState>>();
    // Memos so typing isn't interrupted by unrelated state changes (e.g. pointer moves).
    let count = Memo::new(move |_| state.with(|s| s.selection.len()));
    let single = Memo::new(move |_| {
        state.with(|s| match s.selection.as_slice() {
            [id] => s.doc().object(*id).cloned().map(|o| {
                let about = About::new(s.doc(), &o);
                (o, about)
            }),
            _ => None,
        })
    });
    let units = Memo::new(move |_| state.with(|s| s.doc().units));
    // always there, so that screen readers notice when it fills
    let steep = move || single.with(|s| s.as_ref().and_then(|(_, a)| a.stairs.steep.clone()));
    let panel = move || {
        match (count.get(), single.get()) {
        (0, _) => None,
        (1, Some((object, about))) => Some(
            view! { <aside class="card inspector"><ObjectPanel object=object units=units.get() about=about /></aside> }
                .into_any(),
        ),
        (n, _) => Some(view! {
            <aside class="card inspector small">
                <p class="multi-count">{format!("{n} {}", EN.n_selected)}</p>
                <SharedWalls />
                <SharedRoofs />
                <Arrange count=n />
                <SelectionActions />
            </aside>
        }.into_any()),
    }
    };
    view! {
        {panel}
        <p class="sr-only" role="status">{steep}</p>
    }
}
