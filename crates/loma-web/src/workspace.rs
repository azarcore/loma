//! What this browser remembers about the screen around the plan: the tool
//! panel's size, its folded groups, and whether letter keys pick tools.

use leptos::prelude::*;
use loma_editor::tool_list::GroupId;
use loma_editor::workspace::{PanelSize, read_folds, starting_panel, write_folds};

const PANEL_KEY: &str = "loma.panel";
const FOLDS_KEY: &str = "loma.folds";
const LETTERS_KEY: &str = "loma.keys";

#[derive(Clone, Copy)]
pub struct Workspace {
    pub panel: RwSignal<PanelSize>,
    pub folds: RwSignal<Vec<GroupId>>,
    /// Whether single keys (B for a bed, / for the catalog) do anything.
    pub letter_keys: RwSignal<bool>,
}

fn storage() -> Option<web_sys::Storage> {
    web_sys::window().and_then(|w| w.local_storage().ok().flatten())
}

fn read(key: &str) -> Option<String> {
    storage()?.get_item(key).ok().flatten()
}

fn save(key: &str, value: &str) {
    if let Some(s) = storage() {
        let _ = s.set_item(key, value);
    }
}

pub fn provide_workspace() {
    let width = web_sys::window()
        .and_then(|w| w.inner_width().ok())
        .and_then(|w| w.as_f64())
        .unwrap_or(1280.0);
    provide_context(Workspace {
        panel: RwSignal::new(starting_panel(read(PANEL_KEY).as_deref(), width)),
        folds: RwSignal::new(read_folds(read(FOLDS_KEY).as_deref())),
        letter_keys: RwSignal::new(read(LETTERS_KEY).as_deref() != Some("0")),
    });
}

impl Workspace {
    pub fn set_panel(self, size: PanelSize) {
        self.panel.set(size);
        save(PANEL_KEY, size.saved());
    }

    pub fn toggle_fold(self, group: GroupId) {
        self.folds.update(|folds| {
            if folds.contains(&group) {
                folds.retain(|g| *g != group);
            } else {
                folds.push(group);
            }
        });
        save(FOLDS_KEY, &self.folds.with_untracked(|f| write_folds(f)));
    }

    pub fn set_letter_keys(self, on: bool) {
        self.letter_keys.set(on);
        save(LETTERS_KEY, if on { "1" } else { "0" });
    }
}

/// The panels on the plan's right edge share one place: opening one closes
/// the others.
pub fn one_right_panel_at_a_time() {
    let panels = [
        expect_context::<crate::layers::LayersOpen>().0,
        expect_context::<crate::list::ListOpen>().0,
        expect_context::<crate::print::PrintOpen>().0,
        expect_context::<crate::trace::Trace>().open,
        expect_context::<crate::hub::Hub>().open,
        expect_context::<crate::care::CareUi>().products_open,
    ];
    for (i, panel) in panels.into_iter().enumerate() {
        Effect::new(move |_| {
            if !panel.get() {
                return;
            }
            for (j, other) in panels.into_iter().enumerate() {
                if i != j && other.get_untracked() {
                    other.set(false);
                }
            }
        });
    }
}
