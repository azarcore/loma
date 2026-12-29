//! The bar along the bottom: what to do next, the scale, names, snapping,
//! units and zoom.

use leptos::prelude::*;
use loma_core::units::{UnitSystem, format_length};
use loma_editor::state::{EditorState, Mode};
use loma_editor::strings::EN;
use loma_editor::tools::{Input, Key, Modifiers, ToolKind, hint};
use loma_editor::viewport::{Viewport, scale_bar_length};

use crate::app::{Cursor, now};
use crate::layers::{PlanNames, set_names};

/// The longest the scale bar may be (px).
const SCALE_PX: f64 = 100.0;

/// What to do next with the current tool, plus Finish / Undo point / Cancel
/// while a line or shape is being drawn (so no keyboard is needed).
#[component]
pub fn NextStep() -> impl IntoView {
    let state = expect_context::<RwSignal<EditorState>>();
    let info = Memo::new(move |_| {
        state.with(|s| {
            let text = if let Some(notice) = s.notice() {
                notice
            } else if s.node_mode() {
                EN.hint_node
            } else {
                hint(
                    s.tool(),
                    s.points_placed(),
                    s.doc().background.is_some(),
                    &EN,
                )
            };
            (text, s.points_placed())
        })
    });
    // Finish and Undo point only make sense while a line or shape is being drawn.
    let line_tool = Memo::new(move |_| {
        state.with(|s| matches!(s.tool(), ToolKind::Polygon(_) | ToolKind::Polyline(_)))
    });
    let other_tool = Memo::new(move |_| {
        state.with(|s| {
            matches!(
                s.tool(),
                ToolKind::Dimension | ToolKind::Measure | ToolKind::Rect(_) | ToolKind::Ellipse(_)
            )
        })
    });
    let sizing =
        Memo::new(move |_| state.with(|s| s.points_placed() > 0 && s.size_kind().is_some()));
    let size_box = expect_context::<crate::size_box::SizeUi>();
    let type_size = move || {
        view! {
            <Show when=move || sizing.get()>
                <button class="hint-btn" on:click=move |_| { crate::size_box::open(state, size_box, ""); }>
                    {EN.type_size}
                </button>
            </Show>
        }
    };
    let key = move |k: Key| state.update(|s| s.handle(Input::Key(k, Modifiers::default()), now()));
    // Set scale: after two clicks, type the real distance here.
    let scaling = Memo::new(move |_| state.with(|s| s.pending_scale().is_some()));
    let distance = RwSignal::new(String::new());
    let scale_error = RwSignal::new(None::<&'static str>);
    let apply = move || {
        let text = distance.get_untracked();
        let mut result = Ok(());
        state.update(|s| result = s.apply_scale(&text, now()));
        match result {
            Ok(()) => {
                scale_error.set(None);
                distance.set(String::new());
            }
            Err(e) => scale_error.set(Some(e.message(&EN))),
        }
    };
    view! {
        <div class="next-step">
            <span class="hint-text" role="status" title=move || info.get().0>{move || info.get().0}</span>
            <Show when=move || scaling.get()>
                <input class="hint-input" type="text" placeholder=EN.scale_placeholder prop:value=move || distance.get()
                    on:input=move |e| distance.set(event_target_value(&e))
                    on:keydown=move |e: leptos::ev::KeyboardEvent| if e.key() == "Enter" { apply() } />
                <button class="hint-btn primary" on:click=move |_| apply()>{EN.apply}</button>
                <button class="hint-btn" on:click=move |_| key(Key::Escape)>{EN.cancel}</button>
                {move || scale_error.get().map(|m| view! { <span class="hint-error">{m}</span> })}
            </Show>
            <Show when=move || { info.get().1 > 0 && other_tool.get() }>
                {type_size()}
                <button class="hint-btn" on:click=move |_| key(Key::Escape)>{EN.cancel}</button>
            </Show>
            <Show when=move || { info.get().1 > 0 && line_tool.get() }>
                <button class="hint-btn primary" on:click=move |_| key(Key::Enter)>{EN.finish}</button>
                {type_size()}
                <button class="hint-btn" on:click=move |_| state.update(|s| { s.undo(now()); })>{EN.undo_point}</button>
                <button class="hint-btn" on:click=move |_| key(Key::Escape)>{EN.cancel}</button>
            </Show>
        </div>
    }
}

/// A length on the plan, drawn to scale.
#[component]
fn ScaleBar() -> impl IntoView {
    let state = expect_context::<RwSignal<EditorState>>();
    let view_info = Memo::new(move |_| state.with(|s| (s.viewport.scale, s.doc().units)));
    move || {
        let (scale, units) = view_info.get();
        let len = scale_bar_length(scale, units, SCALE_PX);
        let px = len * scale;
        let seg = px / 4.0;
        let blocks = (0..4)
            .map(|i| {
                let class = if i % 2 == 0 { "bar-dark" } else { "bar-light" };
                view! { <rect x=i as f64 * seg y="0" width=seg height="5" class=class /> }
            })
            .collect_view();
        view! {
            <span class="scale-bar">
                <svg width=px + 2.0 height="7" viewBox=format!("-1 -1 {} 7", px + 2.0) aria-hidden="true">
                    {blocks}
                    <rect x="0" y="0" width=px height="5" class="bar-frame" />
                </svg>
                {format_length(len, units)}
            </span>
        }
    }
}

/// A switch of the status bar.
fn switch(
    label: &'static str,
    title: &'static str,
    on: impl Fn() -> bool + Send + 'static,
    flip: impl Fn() + 'static,
) -> impl IntoView {
    view! {
        <button class="status-btn" aria-label=title data-tip=title aria-pressed=move || on().to_string()
            on:click=move |_| flip()>{label}</button>
    }
}

#[component]
pub fn StatusBar() -> impl IntoView {
    let state = expect_context::<RwSignal<EditorState>>();
    let PlanNames(names) = expect_context::<PlanNames>();
    let Cursor(cursor) = expect_context::<Cursor>();
    let design = Memo::new(move |_| state.with(|s| s.mode() == Mode::Design));
    let units = Memo::new(move |_| state.with(|s| s.doc().units));
    let grid = Memo::new(move |_| state.with(|s| s.snap_grid));
    let objects = Memo::new(move |_| state.with(|s| s.snap_objects));
    let zoom = Memo::new(move |_| {
        state.with(|s| (s.viewport.scale / Viewport::DEFAULT_SCALE * 100.0).round())
    });
    let position = move || {
        let u = units.get();
        cursor
            .get()
            .map(|p| format!("{}, {}", format_length(p.x, u), format_length(p.y, u)))
    };
    let units_name = move || match units.get() {
        UnitSystem::Metric => EN.units_metric,
        UnitSystem::Imperial => EN.units_imperial,
    };
    // phones show this bar only while it has something to say
    let busy = Memo::new(move |_| {
        state.with(|s| {
            s.mode() == Mode::Design
                && (s.points_placed() > 0
                    || s.pending_scale().is_some()
                    || s.notice().is_some()
                    || matches!(s.tool(), ToolKind::SetScale))
        })
    });
    let other_units = move |_| {
        let next = match units.get_untracked() {
            UnitSystem::Metric => UnitSystem::Imperial,
            UnitSystem::Imperial => UnitSystem::Metric,
        };
        state.update(|s| s.set_units(next, now()));
    };
    view! {
        <footer class="status-bar" class:busy=move || busy.get()>
            <Show when=move || design.get()><NextStep /></Show>
            <span class="bar-space"></span>
            <span class="position">{position}</span>
            <ScaleBar />
            <div class="status-group">
                {switch(EN.names_short, EN.names_on_plan, move || names.get(),
                    move || set_names(names, !names.get_untracked()))}
                <Show when=move || design.get()>
                    {switch(EN.grid_short, EN.snap_grid, move || grid.get(),
                        move || state.update(|s| s.snap_grid = !s.snap_grid))}
                    {switch(EN.objects_short, EN.snap_objects, move || objects.get(),
                        move || state.update(|s| s.snap_objects = !s.snap_objects))}
                </Show>
                <button class="status-btn" aria-label=move || format!("{}: {}", EN.units_label, units_name())
                    data-tip=EN.units_label on:click=other_units>{units_name}</button>
                <button class="status-btn zoom" aria-label=move || format!("{} ({}%)", EN.fit, zoom.get())
                    data-tip=EN.fit on:click=move |_| state.update(|s| s.fit_to_content())>
                    {move || format!("{}%", zoom.get())}
                </button>
            </div>
        </footer>
    }
}
