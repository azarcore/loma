//! The ⋯ menu: things needed now and then.

use leptos::ev;
use leptos::prelude::*;
use loma_core::units::UnitSystem;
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
    let Ok(items) = menu.query_selector_all("[role^=menuitem]") else {
        return;
    };
    let n = items.length() as i32;
    if n == 0 {
        return;
    }
    let active = document().and_then(|d| d.active_element());
    let at = (0..n).find(|i| {
        items
            .item(*i as u32)
            .zip(active.as_ref())
            .is_some_and(|(item, a)| a.is_same_node(Some(&item)))
    });
    let next = at.map_or(0, |i| (i + step).rem_euclid(n));
    if let Some(el) = items
        .item(next as u32)
        .and_then(|e| e.dyn_into::<web_sys::HtmlElement>().ok())
    {
        let _ = el.focus();
    }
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
