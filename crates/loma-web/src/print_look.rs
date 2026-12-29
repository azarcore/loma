//! How prints and pictures look: in colour or black-line, with or without a
//! plant key. One choice for both, remembered by this browser.

use leptos::prelude::*;
use loma_editor::part::Part;
use loma_editor::plant_key::key_rows;
use loma_editor::state::EditorState;
use loma_editor::strings::EN;

use crate::plan_art::PlanStyle;

const LINE_KEY: &str = "loma.print-line";
const PLANT_KEY: &str = "loma.print-key";

/// What the person chose, also while a key isn't possible.
#[derive(Clone, Copy)]
pub struct PrintLook(pub RwSignal<PlanStyle>);

fn storage() -> Option<web_sys::Storage> {
    web_sys::window().and_then(|w| w.local_storage().ok().flatten())
}

pub fn provide_print_look() {
    let on = |key| {
        storage()
            .and_then(|s| s.get_item(key).ok().flatten())
            .as_deref()
            == Some("1")
    };
    provide_context(PrintLook(RwSignal::new(PlanStyle {
        line: on(LINE_KEY),
        key: on(PLANT_KEY),
    })));
}

fn choose(look: RwSignal<PlanStyle>, change: impl FnOnce(&mut PlanStyle)) {
    look.update(change);
    let now = look.get_untracked();
    if let Some(s) = storage() {
        for (key, on) in [(LINE_KEY, now.line), (PLANT_KEY, now.key)] {
            let _ = s.set_item(key, if on { "1" } else { "0" });
        }
    }
}

/// How many kinds a key would list, or why there can't be one.
fn kinds(s: &EditorState) -> Result<usize, &'static str> {
    if s.part() != Part::Garden {
        return Err(EN.key_garden_only);
    }
    match key_rows(s.doc()).len() {
        0 => Err(EN.key_no_plants),
        n => Ok(n),
    }
}

impl PrintLook {
    /// The look to print with now: the key only where there can be one.
    pub fn now(self, s: &EditorState) -> PlanStyle {
        let chosen = self.0.get();
        PlanStyle {
            key: chosen.key && kinds(s).is_ok(),
            ..chosen
        }
    }
}

/// Colour or black-line, and the plant key.
#[component]
pub fn LookControls() -> impl IntoView {
    let state = expect_context::<RwSignal<EditorState>>();
    let PrintLook(look) = expect_context::<PrintLook>();
    let why_not = Memo::new(move |_| state.with(|s| kinds(s).err()));
    let style = move |line: bool, name: &'static str| {
        view! {
            <button aria-pressed=move || (look.get().line == line).to_string()
                on:click=move |_| choose(look, |l| l.line = line)>{name}</button>
        }
    };
    view! {
        <div class="print-row">
            <span>{EN.drawing_style}</span>
            <div class="segmented" role="group" aria-label=EN.drawing_style>
                {style(false, EN.in_colour)}
                {style(true, EN.black_line)}
            </div>
        </div>
        <label class="print-row print-check">
            <input type="checkbox" prop:checked=move || look.get().key && why_not.get().is_none()
                disabled=move || why_not.get().is_some()
                on:change=move |e| choose(look, |l| l.key = event_target_checked(&e)) />
            <span>{EN.plant_key}<small>{move || why_not.get().unwrap_or(EN.key_about)}</small></span>
        </label>
    }
}
