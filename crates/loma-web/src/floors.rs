//! The floor button in the top bar, and its menu: go to a floor, add one,
//! name it, set its ceiling, delete it.

use leptos::ev;
use leptos::prelude::*;
use loma_core::model::StoreyId;
use loma_core::units::format_length;
use loma_editor::floors::floor_name;
use loma_editor::inspector::FieldError;
use loma_editor::part::Part;
use loma_editor::state::EditorState;
use loma_editor::strings::EN;
use wasm_bindgen::JsCast;

use crate::app::now;
use crate::icons::{Icon, icon};

const BUTTON_ID: &str = "floor-button";
/// The menu's width, and how near the page's edge it comes (px).
const MENU_WIDTH: f64 = 256.0;
const EDGE: f64 = 8.0;

/// Whether the floor menu is open.
#[derive(Clone, Copy)]
pub struct FloorsOpen(pub RwSignal<bool>);

fn button() -> Option<web_sys::HtmlElement> {
    web_sys::window()?
        .document()?
        .get_element_by_id(BUTTON_ID)?
        .dyn_into()
        .ok()
}

fn focus_button() {
    if let Some(b) = button() {
        let _ = b.focus();
    }
}

/// Leave the text box being typed in, so what was typed counts.
fn leave_field() {
    if let Some(el) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.active_element())
        .and_then(|e| e.dyn_into::<web_sys::HtmlInputElement>().ok())
    {
        let _ = el.blur();
    }
}

/// The floor on screen, in House.
#[component]
pub fn FloorSwitch() -> impl IntoView {
    let state = expect_context::<RwSignal<EditorState>>();
    let FloorsOpen(open) = expect_context::<FloorsOpen>();
    let house = Memo::new(move |_| state.with(|s| s.part() == Part::House));
    let name = Memo::new(move |_| state.with(|s| floor_name(s.doc(), s.floor())));
    view! {
        <Show when=move || house.get()>
            <button id=BUTTON_ID class="floor-btn" aria-haspopup="dialog" data-tip=EN.floor_keys
                aria-label=move || format!("{}: {}", EN.floors_label, name.get())
                aria-expanded=move || open.get().to_string()
                on:click=move |_| { leave_field(); open.update(|o| *o = !*o) }>
                <span class="floor-btn-name">{move || name.get()}</span>
                <span class="chevron" aria-hidden="true"></span>
            </button>
        </Show>
    }
}

/// A text box showing `shown`; `commit` takes what was typed.
#[component]
fn FloorField(
    id: &'static str,
    label: &'static str,
    shown: Memo<String>,
    commit: Callback<String, Result<(), FieldError>>,
) -> impl IntoView {
    let text = RwSignal::new(String::new());
    let error = RwSignal::new(None::<&'static str>);
    Effect::new(move |_| {
        text.set(shown.get());
        error.set(None);
    });
    let try_commit = move || {
        // the menu may already be gone
        let Some(input) = text.try_get_untracked() else {
            return;
        };
        match commit.run(input) {
            Ok(()) => {
                error.set(None);
                text.set(shown.get_untracked());
            }
            Err(e) => error.set(Some(e.message(&EN))),
        }
    };
    view! {
        <div class="field wide">
            <label for=id>{label}</label>
            <input type="text" id=id autocomplete="off" prop:value=move || text.get()
                class:invalid=move || error.get().is_some()
                on:input=move |e| text.set(event_target_value(&e))
                on:keydown=move |e: ev::KeyboardEvent| match e.key().as_str() {
                    "Enter" => try_commit(),
                    "Escape" => text.set(shown.get_untracked()),
                    _ => {}
                }
                on:blur=move |_| try_commit() />
            {move || error.get().map(|m| view! { <span class="error" role="alert">{m}</span> })}
        </div>
    }
}

#[component]
fn Menu() -> impl IntoView {
    let state = expect_context::<RwSignal<EditorState>>();
    let FloorsOpen(open) = expect_context::<FloorsOpen>();
    let several = Memo::new(move |_| state.with(|s| !s.doc().storeys.is_empty()));
    let current = Memo::new(move |_| state.with(|s| s.floor()));
    let can_add = Memo::new(move |_| state.with(|s| s.can_add_floor()));
    // the highest first, as they stand
    let floors = Memo::new(move |_| {
        state.with(|s| {
            let above = s.doc().storeys.iter().rev().map(|f| Some(f.id));
            let all: Vec<(Option<StoreyId>, String)> = above
                .chain([None])
                .map(|f| (f, floor_name(s.doc(), f)))
                .collect();
            all
        })
    });
    let done = move |e: &ev::MouseEvent| {
        open.set(false);
        if e.detail() == 0 {
            focus_button(); // chosen with the keyboard: stay there
        }
    };
    let list = move || {
        let rows = floors.get().into_iter().map(|(floor, name)| {
            view! {
                <button class="menu-item" aria-pressed=move || (current.get() == floor).to_string()
                    on:click=move |e| { state.update(|s| s.set_floor(floor)); done(&e); }>
                    <span class="menu-tick">
                        {move || (current.get() == floor).then(|| icon(Icon::Check))}
                    </span>
                    <span class="floor-name">{name}</span>
                </button>
            }
        });
        view! { <div role="group" aria-label=EN.floors_label>{rows.collect_view()}</div><hr /> }
    };
    // the boxes are for the floor on screen: new ones for another
    let fields = move || {
        let floor = current.get();
        let name = Memo::new(move |_| state.with(|s| floor_name(s.doc(), floor)));
        let ceiling = Memo::new(move |_| {
            state.with(|s| format_length(s.doc().ceiling(floor), s.doc().units))
        });
        let set_name = Callback::new(move |text: String| {
            if let Some(id) = floor {
                state.update(|s| s.rename_floor(id, &text, now()));
            }
            Ok(())
        });
        let set_ceiling = Callback::new(move |text: String| {
            let mut result = Ok(());
            state.update(|s| result = s.set_ceiling(floor, &text, now()));
            result
        });
        view! {
            <div class="tiles floor-fields">
                {floor.is_some().then(|| view! {
                    <FloorField id="floor-name" label=EN.floor_name shown=name commit=set_name />
                })}
                <FloorField id="floor-ceiling" label=EN.ceiling_height shown=ceiling commit=set_ceiling />
            </div>
            <hr />
        }
    };
    let menu = NodeRef::<leptos::html::Div>::new();
    Effect::new(move |_| {
        if let Some(el) = menu.get() {
            request_animation_frame(move || {
                let on = el
                    .query_selector("[aria-pressed=true], button")
                    .ok()
                    .flatten();
                if let Some(b) = on.and_then(|e| e.dyn_into::<web_sys::HtmlElement>().ok()) {
                    let _ = b.focus();
                }
            });
        }
    });
    let outside = window_event_listener(ev::pointerdown, move |e| {
        let inside = e
            .target()
            .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
            .is_some_and(|el| {
                el.closest(".floor-menu, #floor-button")
                    .ok()
                    .flatten()
                    .is_some()
            });
        if !inside {
            leave_field();
            open.set(false);
        }
    });
    on_cleanup(move || outside.remove());
    let on_key = move |e: ev::KeyboardEvent| {
        if e.key() == "Escape" {
            e.prevent_default();
            open.set(false);
            focus_button();
        } else if e.ctrl_key() || e.meta_key() {
            return; // Undo works here as everywhere
        }
        // no shortcut may act behind the menu
        e.stop_propagation();
    };
    // under its button, and always on the page
    let left = button().map_or(EDGE, |b| b.get_bounding_client_rect().left());
    let width = web_sys::window()
        .and_then(|w| w.inner_width().ok()?.as_f64())
        .unwrap_or(1000.0);
    let left = left.min(width - MENU_WIDTH - EDGE).max(EDGE);
    view! {
        <div class="floor-menu" role="dialog" aria-label=EN.floors_label node_ref=menu
            style=format!("left:{left:.0}px;width:{MENU_WIDTH}px") on:keydown=on_key>
            {move || several.get().then(list)}
            {move || several.get().then(fields)}
            <button class="menu-item" disabled=move || !can_add.get()
                on:click=move |e| { state.update(|s| { s.add_floor(now()); }); done(&e); }>
                <span class="menu-tick">{icon(Icon::Plus)}</span>{EN.add_floor}
            </button>
            {move || current.get().map(|id| view! {
                <button class="menu-item danger"
                    on:click=move |e| { state.update(|s| s.delete_floor(id, now())); done(&e); }>
                    <span class="menu-tick"></span>{EN.delete_floor}
                </button>
            })}
        </div>
    }
}

#[component]
pub fn FloorMenu() -> impl IntoView {
    let state = expect_context::<RwSignal<EditorState>>();
    let FloorsOpen(open) = expect_context::<FloorsOpen>();
    let house = Memo::new(move |_| state.with(|s| s.part() == Part::House));
    view! { <Show when=move || open.get() && house.get()><Menu /></Show> }
}
