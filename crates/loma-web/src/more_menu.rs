//! The ⋯ menu: things needed now and then.

use leptos::ev;
use leptos::prelude::*;
use loma_core::units::UnitSystem;
use loma_editor::part::Part;
use loma_editor::state::{EditorState, Mode};
use loma_editor::strings::EN;
use wasm_bindgen::JsCast;

use crate::app::now;
use crate::icons::{Icon, icon};
use crate::workspace::Workspace;

pub const MORE_ID: &str = "more-button";

/// Whether the ⋯ menu is open.
#[derive(Clone, Copy)]
pub struct MoreOpen(pub RwSignal<bool>);

fn document() -> Option<web_sys::Document> {
    web_sys::window().and_then(|w| w.document())
}

/// Put the keyboard back on the ⋯ button.
fn focus_button() {
    if let Some(el) = document()
        .and_then(|d| d.get_element_by_id(MORE_ID))
        .and_then(|e| e.dyn_into::<web_sys::HtmlElement>().ok())
    {
        let _ = el.focus();
    }
}

/// Move the keyboard `step` items down the menu, round its ends; from
/// outside the items, to the first.
fn move_focus(menu: &web_sys::Element, step: i32) {
    let Ok(all) = menu.query_selector_all("[role^=menuitem]") else {
        return;
    };
    // only phones show some of them
    let items: Vec<web_sys::HtmlElement> = (0..all.length())
        .filter_map(|i| all.item(i)?.dyn_into::<web_sys::HtmlElement>().ok())
        .filter(|el| el.offset_parent().is_some())
        .collect();
    let n = items.len() as i32;
    if n == 0 {
        return;
    }
    let active = document().and_then(|d| d.active_element());
    let at = items
        .iter()
        .position(|el| active.as_ref().is_some_and(|a| a.is_same_node(Some(el))));
    let next = at.map_or(0, |i| (i as i32 + step).rem_euclid(n));
    let _ = items[next as usize].focus();
}

/// One line of the menu. `ticked` is `None` for lines that aren't choices.
fn item(
    label: &'static str,
    role: &'static str,
    ticked: impl Fn() -> Option<bool> + Send + Sync + 'static,
    run: impl Fn() + 'static,
) -> impl IntoView {
    let MoreOpen(open) = expect_context::<MoreOpen>();
    let ticked = Memo::new(move |_| ticked());
    view! {
        <button class="menu-item" role=role tabindex="-1" aria-checked=move || ticked.get().map(|t| t.to_string())
            on:click=move |e: ev::MouseEvent| {
                open.set(false);
                if e.detail() == 0 {
                    focus_button(); // chosen with the keyboard: stay there
                }
                run();
            }>
            <span class="menu-tick">{move || (ticked.get() == Some(true)).then(|| icon(Icon::Check))}</span>
            {label}
        </button>
    }
}

#[component]
fn Menu() -> impl IntoView {
    let state = expect_context::<RwSignal<EditorState>>();
    let MoreOpen(open) = expect_context::<MoreOpen>();
    let trace = expect_context::<crate::trace::Trace>();
    let hub = expect_context::<crate::hub::Hub>();
    let workspace = expect_context::<Workspace>();
    let design = move || state.with(|s| s.mode() == Mode::Design);
    let view = {
        let layers = expect_context::<crate::layers::LayersOpen>().0;
        let print = expect_context::<crate::print::PrintOpen>().0;
        let list = expect_context::<crate::list::ListOpen>().0;
        let sun = expect_context::<crate::sunmap::SunMap>();
        let compass = expect_context::<crate::app::CompassBox>();
        let view3d = expect_context::<crate::view3d::View3d>();
        let names = expect_context::<crate::layers::PlanNames>().0;
        let grid = move || Some(state.with(|s| s.snap_grid));
        let objects = move || Some(state.with(|s| s.snap_objects));
        // what has no room in a phone's bars
        view! {
            <div class="phone-only" role="none">
                <Show when=move || !design()>
                    {item(EN.list_title, "menuitem", || None, move || list.set(true))}
                    {item(EN.view_3d, "menuitem", || None, move || crate::view3d::open_3d(view3d, state))}
                </Show>
                // very narrow phones have no room for it beside the floor
                <Show when=move || state.with(|s| s.part() == Part::House)>
                    <div class="tight-only" role="none">
                        {item(EN.view_3d, "menuitem", || None, move || crate::view3d::open_3d(view3d, state))}
                    </div>
                </Show>
                <Show when=design>
                    {item(EN.layers, "menuitem", || None, move || layers.set(true))}
                </Show>
                {item(EN.print, "menuitem", || None, move || print.set(true))}
                {item(EN.fit, "menuitem", || None, move || crate::canvas::fit_plan(state))}
                <hr />
                {item(EN.sun_map, "menuitemcheckbox", move || Some(sun.on.get()),
                    move || crate::sunmap::toggle(sun, state, compass))}
                {item(EN.names_on_plan, "menuitemcheckbox", move || Some(names.get()),
                    move || crate::layers::set_names(names, !names.get_untracked()))}
                <Show when=design>
                    {item(EN.snap_grid, "menuitemcheckbox", grid,
                        move || state.update(|s| s.snap_grid = !s.snap_grid))}
                    {item(EN.snap_objects, "menuitemcheckbox", objects,
                        move || state.update(|s| s.snap_objects = !s.snap_objects))}
                </Show>
                <hr />
            </div>
        }
    };
    let units = move || state.with(|s| s.doc().units);
    let choose_units = move |u: UnitSystem| {
        item(
            if u == UnitSystem::Metric {
                EN.units_metric
            } else {
                EN.units_imperial
            },
            "menuitemradio",
            move || Some(units() == u),
            move || state.update(|s| s.set_units(u, now())),
        )
    };
    let menu = NodeRef::<leptos::html::Div>::new();
    Effect::new(move |_| {
        if let Some(el) = menu.get() {
            request_animation_frame(move || move_focus(&el, 1));
        }
    });
    let outside = window_event_listener(ev::pointerdown, move |e| {
        let inside = e
            .target()
            .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
            .is_some_and(|el| {
                el.closest(".more-menu, #more-button")
                    .ok()
                    .flatten()
                    .is_some()
            });
        if !inside {
            open.set(false);
        }
    });
    on_cleanup(move || outside.remove());
    let on_key = move |e: ev::KeyboardEvent| {
        let Some(el) = menu.get_untracked() else {
            return;
        };
        match e.key().as_str() {
            "ArrowDown" => move_focus(&el, 1),
            "ArrowUp" => move_focus(&el, -1),
            "Escape" => {
                open.set(false);
                focus_button();
            }
            "Tab" => {
                open.set(false);
                focus_button();
                e.stop_propagation();
                return;
            }
            // the browser presses the line itself
            "Enter" | " " => {
                e.stop_propagation();
                return;
            }
            _ => {}
        }
        // the menu has the keyboard: no shortcut may act behind it
        e.prevent_default();
        e.stop_propagation();
    };
    view! {
        <div class="more-menu" role="menu" aria-label=EN.more node_ref=menu on:keydown=on_key>
            {view}
            <Show when=design>
                {item(EN.tool_trace, "menuitem", || None, move || trace.open.set(true))}
            </Show>
            {item(EN.devices, "menuitem", || None, move || hub.open.set(true))}
            <hr />
            {choose_units(UnitSystem::Metric)}
            {choose_units(UnitSystem::Imperial)}
            <hr />
            {item(EN.letter_keys, "menuitemcheckbox", move || Some(workspace.letter_keys.get()),
                move || workspace.set_letter_keys(!workspace.letter_keys.get_untracked()))}
        </div>
    }
}

#[component]
pub fn MoreMenu() -> impl IntoView {
    let MoreOpen(open) = expect_context::<MoreOpen>();
    view! { <Show when=move || open.get()><Menu /></Show> }
}
