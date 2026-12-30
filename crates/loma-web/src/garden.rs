//! Garden mode in the browser: the Design / Garden switch, today's date, and
//! the health marks drawn on the plan.

use leptos::prelude::*;
use loma_core::date::Date;
use loma_core::geometry::Point;
use loma_core::model::{Document, Health, ObjectKind};
use loma_editor::calendar::{BADGE_PX, DOT_PX, badge_place, dot_place};
use loma_editor::care::{GardenMark, garden_marks};
use loma_editor::part::Part;
use loma_editor::state::{EditorState, Mode};
use loma_editor::strings::EN;

const MODE_KEY: &str = "loma-mode";

/// On phones, taps add to or remove from the selection instead of replacing it.
#[derive(Clone, Copy)]
pub struct SelectSeveral(pub RwSignal<bool>);

/// Today in the person's own time zone.
pub fn today() -> Date {
    let d = js_sys::Date::new_0();
    Date::from_ymd(d.get_full_year() as i32, d.get_month() + 1, d.get_date())
        .unwrap_or_else(|| Date::parse("2000-01-01").expect("valid date"))
}

fn storage() -> Option<web_sys::Storage> {
    web_sys::window().and_then(|w| w.local_storage().ok().flatten())
}

/// The mode this browser used last.
pub fn saved_mode() -> Mode {
    match storage().and_then(|s| s.get_item(MODE_KEY).ok().flatten()) {
        Some(m) if m == "garden" => Mode::Garden,
        _ => Mode::Design,
    }
}

/// Switch modes, remember the choice and close the design-only panels.
pub fn set_mode(state: RwSignal<EditorState>, mode: Mode) {
    if state.with_untracked(|s| s.mode()) == mode {
        return;
    }
    state.update(|s| s.set_mode(mode));
    if let Some(s) = storage() {
        let _ = s.set_item(
            MODE_KEY,
            if mode == Mode::Garden {
                "garden"
            } else {
                "design"
            },
        );
    }
    if mode == Mode::Garden {
        if let Some(c) = use_context::<crate::catalog::CatalogOpen>() {
            c.0.set(false);
        }
        if let Some(l) = use_context::<crate::layers::LayersOpen>() {
            l.0.set(false);
        }
        if let Some(t) = use_context::<crate::trace::Trace>() {
            t.open.set(false);
        }
    } else {
        if let Some(SelectSeveral(several)) = use_context::<SelectSeveral>() {
            several.set(false);
        }
        if let Some(ui) = use_context::<crate::care::CareUi>() {
            ui.products_open.set(false);
            ui.form.set(None);
            ui.week_open.set(false);
            ui.task_form.set(None);
        }
    }
}

/// Design / Garden, at the start of the controls.
#[component]
pub fn ModeSwitch() -> impl IntoView {
    let state = expect_context::<RwSignal<EditorState>>();
    let mode = Memo::new(move |_| state.with(|s| s.mode()));
    view! {
        <div class="segmented mode-switch" role="group" aria-label=EN.mode_label>
            <button aria-pressed=move || (mode.get() == Mode::Design).to_string()
                on:click=move |_| set_mode(state, Mode::Design)>{EN.mode_design}</button>
            <button aria-pressed=move || (mode.get() == Mode::Garden).to_string()
                on:click=move |_| set_mode(state, Mode::Garden)>{EN.mode_garden}</button>
        </div>
    }
}

fn part_key(state: RwSignal<EditorState>) -> String {
    format!("loma.part.{}", state.with_untracked(|s| s.doc().id))
}

/// Work on the garden or the house; remembered for this design in this browser.
pub fn set_part(state: RwSignal<EditorState>, part: Part) {
    if part == Part::House {
        set_mode(state, Mode::Design);
        if let Some(c) = use_context::<crate::catalog::CatalogOpen>() {
            c.0.set(false);
        }
    }
    // saved first: `restore_part` re-applies the saved part whenever they differ
    if let Some(s) = storage() {
        let _ = s.set_item(
            &part_key(state),
            if part == Part::House {
                "house"
            } else {
                "garden"
            },
        );
    }
    state.update(|s| s.set_part(part));
}

/// The copy of a design opens in the part the design was in. Called before the
/// editor switches to the copy, or `restore_part` would put it in Garden.
pub fn copy_part(from: uuid::Uuid, to: uuid::Uuid) {
    if let Some(s) = storage()
        && let Ok(Some(part)) = s.get_item(&format!("loma.part.{from}"))
    {
        let _ = s.set_item(&format!("loma.part.{to}"), &part);
    }
}

/// Whenever a design opens, go back to the part last used on it.
pub fn restore_part(state: RwSignal<EditorState>) {
    let week_open = expect_context::<crate::care::CareUi>().week_open;
    restore_part_from(
        state,
        move || storage().and_then(|s| s.get_item(&part_key(state)).ok().flatten()),
        move || week_open.get_untracked(),
    );
}

/// `saved` is the part saved for the open design. `week_open` keeps the first
/// design loaded in Garden: a reminder's link shows This week before it loads.
fn restore_part_from(
    state: RwSignal<EditorState>,
    saved: impl Fn() -> Option<String> + 'static,
    week_open: impl Fn() -> bool + 'static,
) {
    let blank = state.with_untracked(|s| s.doc().id);
    // the design, and the editor's own part: a fresh editor for the same
    // design (e.g. after loading) starts in Garden and must be put back
    let opened = Memo::new(move |_| state.with(|s| (s.doc().id, s.part())));
    Effect::new(move |loaded: Option<bool>| {
        // read, not just `track()`: a memo that is never read never runs, so
        // it would never notice a design opening
        let (id, now) = opened.get();
        let loaded = loaded.unwrap_or(false);
        let first = !loaded && id != blank;
        let part = if saved().as_deref() == Some("house") && !(first && week_open()) {
            Part::House
        } else {
            Part::Garden
        };
        if now != part {
            if part == Part::House {
                set_mode(state, Mode::Design);
                if let Some(c) = use_context::<crate::catalog::CatalogOpen>() {
                    c.0.set(false);
                }
            }
            state.update(|s| s.set_part(part));
        }
        loaded || first
    });
}

/// Garden / House, first in the controls.
#[component]
pub fn PartSwitch() -> impl IntoView {
    let state = expect_context::<RwSignal<EditorState>>();
    let part = Memo::new(move |_| state.with(|s| s.part()));
    view! {
        <div class="segmented part-switch" role="group" aria-label=EN.part_label>
            <button aria-pressed=move || (part.get() == Part::Garden).to_string()
                on:click=move |_| set_part(state, Part::Garden)>{EN.part_garden}</button>
            <button aria-pressed=move || (part.get() == Part::House).to_string()
                on:click=move |_| set_part(state, Part::House)>{EN.part_house}</button>
        </div>
    }
}

fn badge(at: Point, mm: f64) -> impl IntoView {
    let r = BADGE_PX * mm;
    view! {
        <g class="mark-badge">
            <title>{EN.not_safe_to_harvest}</title>
            <circle cx=at.x cy=at.y r=r />
            <text x=at.x y=at.y font-size=11.0 * mm text-anchor="middle" dominant-baseline="central">"!"</text>
        </g>
    }
}

fn mark_view(doc: &Document, m: &GardenMark, mm: f64) -> Option<AnyView> {
    let o = doc.object(m.id)?;
    let class = match m.health {
        Health::Healthy => "",
        Health::Watch => "mark mark-watch",
        Health::Sick => "mark mark-sick",
        Health::Gone => "mark mark-gone",
    };
    let badge = m
        .not_safe
        .then(|| badge_place(&o.kind).map(|at| badge(at, mm)))
        .flatten();
    Some(match &o.kind {
        ObjectKind::Plant {
            position, spread, ..
        } => {
            let r = spread / 2.0;
            let ring = (m.health != Health::Healthy).then(|| {
                let cross = (m.health == Health::Gone).then(|| {
                    let c = r * 0.45;
                    view! {
                        <path class="mark-cross" vector-effect="non-scaling-stroke"
                            d=format!("M{} {}L{} {}M{} {}L{} {}",
                                position.x - c, position.y - c, position.x + c, position.y + c,
                                position.x - c, position.y + c, position.x + c, position.y - c) />
                    }
                });
                view! {
                    <circle class=class cx=position.x cy=position.y r=r + 3.0 * mm
                        vector-effect="non-scaling-stroke" />
                    {cross}
                }
            });
            view! { <g>{ring}{badge}</g> }.into_any()
        }
        ObjectKind::Linear { shape, .. } => {
            let line = (m.health != Health::Healthy).then(|| {
                view! {
                    <path class=format!("{class} open") d=shape.to_bez_path().to_svg()
                        vector-effect="non-scaling-stroke" />
                }
            });
            view! { <g>{line}{badge}</g> }.into_any()
        }
        _ => return None,
    })
}

/// A dot for a plant with a job overdue or due today.
fn due_dot(doc: &Document, id: loma_core::model::ObjectId, mm: f64) -> Option<AnyView> {
    let at = dot_place(&doc.object(id)?.kind)?;
    Some(
        view! {
            <g class="due-dot">
                <title>{EN.sec_overdue}</title>
                <circle cx=at.x cy=at.y r=DOT_PX * mm />
            </g>
        }
        .into_any(),
    )
}

/// Health rings, gone crosses and "not safe to harvest" badges, in Garden mode.
pub fn marks_view(state: RwSignal<EditorState>) -> impl IntoView {
    move || {
        state.with(|s| {
            if s.mode() != Mode::Garden {
                return None;
            }
            let mm = s.viewport.px_to_mm(1.0);
            let doc = s.doc();
            let day = today();
            let views = garden_marks(doc, day)
                .iter()
                .filter_map(|m| mark_view(doc, m, mm))
                .collect_view();
            let dots = loma_editor::calendar::plan_dots(doc, day)
                .into_iter()
                .filter_map(|id| due_dot(doc, id, mm))
                .collect_view();
            Some(view! { <g class="garden-marks">{views}{dots}</g> })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use any_spawner::Executor;
    use std::collections::HashMap;

    fn design() -> Document {
        Document::new("x", 0)
    }

    /// The editor at start-up, with `house` saved for each of `houses`.
    fn start(houses: &[&Document], week_open: bool) -> (Owner, RwSignal<EditorState>) {
        let _ = Executor::init_futures_executor();
        let owner = Owner::new();
        owner.set();
        let state = RwSignal::new(EditorState::new(design(), 1000., 700.));
        let saved: HashMap<_, _> = houses.iter().map(|d| (d.id, "house".to_string())).collect();
        restore_part_from(
            state,
            move || saved.get(&state.with_untracked(|s| s.doc().id)).cloned(),
            move || week_open,
        );
        Executor::poll_local();
        (owner, state)
    }

    fn part_after_opening(state: RwSignal<EditorState>, doc: &Document) -> Part {
        state.update(|s| s.open_document(doc.clone()));
        Executor::poll_local();
        state.with_untracked(|s| s.part())
    }

    #[test]
    fn each_design_opens_in_the_part_last_used_on_it() {
        let (house, garden) = (design(), design());
        let (_owner, state) = start(&[&house], false);
        assert_eq!(state.with_untracked(|s| s.part()), Part::Garden);
        assert_eq!(part_after_opening(state, &house), Part::House);
        assert_eq!(part_after_opening(state, &garden), Part::Garden);
        assert_eq!(part_after_opening(state, &house), Part::House);
    }

    #[test]
    fn a_reminder_link_stays_in_garden_for_the_first_design_only() {
        let (a, b) = (design(), design());
        let (_owner, state) = start(&[&a, &b], true);
        assert_eq!(part_after_opening(state, &a), Part::Garden);
        assert_eq!(part_after_opening(state, &b), Part::House);
    }
}
