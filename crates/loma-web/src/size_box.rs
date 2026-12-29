//! The box where an exact size is typed while drawing: length and angle for a
//! line or shape, width and depth for a rectangle or oval.

use leptos::ev;
use leptos::html::{Div, Input as InputElement};
use leptos::prelude::*;
use loma_editor::sizing::{SizeField, SizeKind};
use loma_editor::state::EditorState;
use loma_editor::strings::EN;

use crate::app::now;

/// The box's size with a message in it, and its distance from the pointer (px).
const WIDTH: f64 = 212.0;
const HEIGHT: f64 = 112.0;
const APART: f64 = 16.0;

/// The box is always on the page, hidden, so that it can take the cursor
/// inside the key press or tap that opens it. Phones only bring up their
/// keyboard then, and fast typing loses no characters.
#[derive(Clone, Copy)]
pub struct SizeUi {
    root: NodeRef<Div>,
    first: NodeRef<InputElement>,
    second: NodeRef<InputElement>,
    /// Its top left corner on the plan (px).
    at: RwSignal<(f64, f64)>,
}

pub fn provide_size_box() {
    provide_context(SizeUi {
        root: NodeRef::new(),
        first: NodeRef::new(),
        second: NodeRef::new(),
        at: RwSignal::new((0.0, 0.0)),
    });
}

/// Next to the pointer, and wholly on the plan.
fn place_for(s: &EditorState) -> (f64, f64) {
    let v = &s.viewport;
    let p = s
        .size_anchor()
        .map(|p| v.world_to_screen(p))
        .unwrap_or_default();
    let fit = |at: f64, size: f64, room: f64| {
        let after = at + APART;
        let at = if after + size > room {
            at - APART - size
        } else {
            after
        };
        at.min(room - size - 8.0).max(8.0)
    };
    (fit(p.x, WIDTH, v.width), fit(p.y, HEIGHT, v.height))
}

/// Open the box with `text` typed, or add `text` to it if it is open, and put
/// the cursor after it. False when there is nothing to size.
pub fn open(state: RwSignal<EditorState>, ui: SizeUi, text: &str) -> bool {
    if state.with_untracked(|s| s.size_kind().is_none()) {
        return false;
    }
    let typed = state.with_untracked(|s| s.size_entry().map(|e| e.first.clone()));
    let text = match typed {
        Some(before) => {
            let all = before + text;
            state.update(|s| s.type_size(SizeField::First, &all));
            all
        }
        None => {
            ui.at.set(state.with_untracked(place_for));
            state.update(|s| s.open_size(text));
            text.to_string()
        }
    };
    if let (Some(root), Some(input)) = (ui.root.get_untracked(), ui.first.get_untracked()) {
        let _ = root.class_list().add_1("shown");
        input.set_value(&text);
        let _ = input.focus();
        let end = text.encode_utf16().count() as u32;
        let _ = input.set_selection_range(end, end);
    }
    true
}

/// Backspace while the cursor isn't in the open box: take off the last
/// character and go back to it.
pub fn rub_out(state: RwSignal<EditorState>, ui: SizeUi) {
    state.update(|s| {
        let mut first = s.size_entry().map(|e| e.first.clone()).unwrap_or_default();
        first.pop();
        s.type_size(SizeField::First, &first);
    });
    open(state, ui, "");
}

fn field_name(kind: SizeKind, field: SizeField) -> &'static str {
    match (kind, field) {
        (SizeKind::Piece, SizeField::First) => EN.size_length,
        (SizeKind::Piece, SizeField::Second) => EN.size_angle,
        (SizeKind::Box, SizeField::First) => EN.size_width,
        (SizeKind::Box, SizeField::Second) => EN.size_depth,
    }
}

#[component]
pub fn SizeBox() -> impl IntoView {
    let state = expect_context::<RwSignal<EditorState>>();
    let ui = expect_context::<SizeUi>();
    let entry = Memo::new(move |_| state.with(|s| s.size_entry().cloned()));
    let live = Memo::new(move |_| state.with(|s| s.live_size().unwrap_or_default()));
    // stays what it was while the box closes
    let kind = Memo::new(move |old: Option<&SizeKind>| {
        state
            .with(|s| s.size_kind())
            .or(old.copied())
            .unwrap_or(SizeKind::Piece)
    });
    let error = Memo::new(move |_| entry.with(|e| e.as_ref().and_then(|e| e.error.clone())));
    let node = move |field| match field {
        SizeField::First => ui.first,
        SizeField::Second => ui.second,
    };
    let go_to = move |field| {
        if let Some(input) = node(field).get_untracked() {
            let _ = input.focus();
            input.select();
        }
    };
    // to the field that is wrong; back to the plan when the box closes
    Effect::new(move |_| {
        if let Some((field, _)) = error.get() {
            go_to(field);
        } else if entry.with(|e| e.is_none()) {
            for input in [ui.first, ui.second] {
                if let Some(input) = input.get_untracked() {
                    let _ = input.blur();
                }
            }
        }
    });
    let on_key = move |e: ev::KeyboardEvent, field: SizeField| {
        if e.is_composing() {
            return;
        }
        match e.key().as_str() {
            "Enter" => state.update(|s| s.place_size(now())),
            "Escape" => state.update(|s| s.close_size()),
            "Tab" => go_to(match field {
                SizeField::First => SizeField::Second,
                SizeField::Second => SizeField::First,
            }),
            _ => return,
        }
        e.prevent_default();
    };
    let field_view = move |field: SizeField| {
        let text = move || {
            entry.with(|e| {
                e.as_ref().map_or(String::new(), |e| match field {
                    SizeField::First => e.first.clone(),
                    SizeField::Second => e.second.clone(),
                })
            })
        };
        let given = move || {
            live.with(|(first, second)| match field {
                SizeField::First => first.clone(),
                SizeField::Second => second.clone(),
            })
        };
        let wrong = move || error.with(|e| e.as_ref().is_some_and(|(f, _)| *f == field));
        view! {
            <label>
                <span>{move || field_name(kind.get(), field)}</span>
                <input type="text" autocomplete="off" node_ref=node(field) prop:value=text placeholder=given
                    aria-invalid=move || wrong().to_string()
                    aria-describedby=move || wrong().then_some("size-error")
                    on:input=move |e| state.update(|s| s.type_size(field, &event_target_value(&e)))
                    on:keydown=move |e| on_key(e, field) />
            </label>
        }
    };
    view! {
        <div class="size-box" class:shown=move || entry.with(|e| e.is_some()) node_ref=ui.root
            role="group" aria-label=EN.type_size
            style:left=move || format!("{}px", ui.at.get().0) style:top=move || format!("{}px", ui.at.get().1)>
            {field_view(SizeField::First)}
            {field_view(SizeField::Second)}
            <p class="size-error" id="size-error" role="alert">
                {move || error.get().map(|(_, e)| e.message(&EN))}
            </p>
        </div>
    }
}
