//! One tooltip for the whole app. It floats over everything, so no panel can
//! cut it off, and it shows on keyboard focus as well as under the mouse.

use leptos::ev;
use leptos::prelude::*;
use wasm_bindgen::JsCast;

/// Space (px) between a control and its tooltip, and to the window's edge.
const GAP: f64 = 8.0;

#[derive(Clone, PartialEq)]
struct Tip {
    text: String,
    /// The control's box in the window: left, top, right, bottom.
    around: (f64, f64, f64, f64),
    beside: bool,
}

fn control(target: Option<web_sys::EventTarget>) -> Option<web_sys::Element> {
    target?
        .dyn_into::<web_sys::Element>()
        .ok()?
        .closest("[data-tip]")
        .ok()
        .flatten()
}

fn tip_for(el: &web_sys::Element) -> Option<Tip> {
    let text = el.get_attribute("data-tip").filter(|t| !t.is_empty())?;
    // a name that can be read on the button needs no tooltip
    let named = el
        .query_selector(".label")
        .ok()
        .flatten()
        .is_some_and(|l| l.get_bounding_client_rect().width() > 0.0);
    if named {
        return None;
    }
    let r = el.get_bounding_client_rect();
    Some(Tip {
        text,
        around: (r.left(), r.top(), r.right(), r.bottom()),
        beside: el.closest(".tool-panel").ok().flatten().is_some(),
    })
}

#[component]
pub fn Tips() -> impl IntoView {
    let tip = RwSignal::new(None::<Tip>);
    let bubble = NodeRef::<leptos::html::Div>::new();
    let place = RwSignal::new((0.0, 0.0));
    let over = window_event_listener(ev::pointerover, move |e| {
        if e.pointer_type() == "touch" {
            return;
        }
        let next = control(e.target()).and_then(|el| tip_for(&el));
        if tip.with_untracked(|t| *t != next) {
            tip.set(next);
        }
    });
    let focus = window_event_listener(ev::focusin, move |e| {
        let by_keyboard = |el: &web_sys::Element| el.matches(":focus-visible").unwrap_or(false);
        tip.set(
            control(e.target())
                .filter(by_keyboard)
                .and_then(|el| tip_for(&el)),
        );
    });
    let hide = move || {
        if tip.with_untracked(Option::is_some) {
            tip.set(None);
        }
    };
    let blur = window_event_listener(ev::focusout, move |_| hide());
    let down = window_event_listener(ev::pointerdown, move |_| hide());
    let key = window_event_listener(ev::keydown, move |e| {
        if e.key() == "Escape" {
            hide();
        }
    });
    on_cleanup(move || {
        over.remove();
        focus.remove();
        blur.remove();
        down.remove();
        key.remove();
    });
    // once the text is in the page its size is known, and so is its place
    Effect::new(move |_| {
        let (Some(tip), Some(el), Some(w)) = (tip.get(), bubble.get(), web_sys::window()) else {
            return;
        };
        let size = el.get_bounding_client_rect();
        let room = |v: Result<wasm_bindgen::JsValue, _>| v.ok().and_then(|v| v.as_f64());
        let win_w = room(w.inner_width()).unwrap_or(0.0);
        let win_h = room(w.inner_height()).unwrap_or(0.0);
        let (left, top, right, bottom) = tip.around;
        let (x, y) = if tip.beside {
            (right + GAP, (top + bottom - size.height()) / 2.0)
        } else {
            let below = bottom + GAP;
            let y = if below + size.height() > win_h - GAP {
                top - GAP - size.height()
            } else {
                below
            };
            ((left + right - size.width()) / 2.0, y)
        };
        place.set((
            x.min(win_w - size.width() - GAP).max(GAP),
            y.min(win_h - size.height() - GAP).max(GAP),
        ));
    });
    view! {
        <div class="tip" node_ref=bubble aria-hidden="true" class:shown=move || tip.with(Option::is_some)
            style:left=move || format!("{}px", place.get().0) style:top=move || format!("{}px", place.get().1)>
            {move || tip.get().map(|t| t.text)}
        </div>
    }
}
