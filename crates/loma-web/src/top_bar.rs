//! The bar along the top: which design, which part of the home, what can be
//! done with it.

use leptos::prelude::*;
use loma_editor::part::Part;
use loma_editor::state::{EditorState, Mode};
use loma_editor::strings::EN;

use crate::app::now;
use crate::icons::{Icon, icon};
use crate::library::{DesignsOpen, Library, SaveStatus};
use crate::more_menu::{MORE_ID, MoreOpen};

/// Where phones have a button of the top bar.
#[derive(Clone, Copy)]
pub enum OnPhones {
    Bar,
    /// In the ⋯ menu.
    Menu,
    /// In the bar, but in the ⋯ menu in Care.
    MenuInCare,
    /// The same, and in the ⋯ menu in House where the phone is very narrow.
    MenuInCareOrTight,
}

/// A button of the top bar: an icon with its name, which goes where there is
/// no room. `pressed` is `None` for buttons that aren't switches. `on_phones`
/// says where phones have it: their bar has room for two of these.
pub fn bar_button(
    on_phones: OnPhones,
    symbol: Icon,
    label: &'static str,
    title: &'static str,
    pressed: impl Fn() -> Option<bool> + Send + Sync + 'static,
    run: impl Fn() + 'static,
) -> impl IntoView {
    let class = match on_phones {
        OnPhones::Bar => "bar-btn",
        OnPhones::Menu => "bar-btn in-menu",
        OnPhones::MenuInCare => "bar-btn in-menu-in-care",
        OnPhones::MenuInCareOrTight => "bar-btn in-menu-in-care in-menu-if-tight",
    };
    view! {
        <button class=class aria-label=title data-tip=title
            aria-pressed=move || pressed().map(|p| p.to_string()) on:click=move |_| run()>
            {icon(symbol)}<span class="label">{label}</span>
        </button>
    }
}

/// Which design this is, and whether it is saved; opens My designs.
#[component]
fn DesignButton() -> impl IntoView {
    let state = expect_context::<RwSignal<EditorState>>();
    let name = Memo::new(move |_| state.with(|s| s.doc().name.clone()));
    let lib = expect_context::<Library>();
    let DesignsOpen(open) = expect_context::<DesignsOpen>();
    let status = move || match lib.status.get() {
        SaveStatus::Saved => ("saved", EN.saved),
        SaveStatus::Saving => ("saving", EN.saving),
        SaveStatus::Unsaved => ("unsaved", EN.save_failed),
        SaveStatus::Unavailable => ("unavailable", EN.not_saved),
    };
    view! {
        <button class="design-btn" aria-expanded=move || open.get().to_string()
            aria-label=move || format!("{}: {}, {}", EN.my_designs, name.get(), status().1)
            on:click=move |_| open.update(|o| *o = !*o)>
            <span class="logo">{icon(Icon::Leaf)}</span>
            <strong class="design-title-text">{move || name.get()}</strong>
            <span class="save-status" data-status=move || status().0 title=move || status().1>
                <span class="save-word">{move || status().1}</span>
            </span>
            <span class="chevron" aria-hidden="true"></span>
        </button>
    }
}

#[component]
pub fn TopBar() -> impl IntoView {
    let state = expect_context::<RwSignal<EditorState>>();
    let can_undo = Memo::new(move |_| state.with(|s| s.can_undo()));
    let can_redo = Memo::new(move |_| state.with(|s| s.can_redo()));
    let design = Memo::new(move |_| state.with(|s| s.mode() == Mode::Design));
    let house = Memo::new(move |_| state.with(|s| s.part() == Part::House));
    let crate::print::PrintOpen(print_open) = expect_context::<crate::print::PrintOpen>();
    let crate::list::ListOpen(list_open) = expect_context::<crate::list::ListOpen>();
    let crate::layers::LayersOpen(layers_open) = expect_context::<crate::layers::LayersOpen>();
    let care = expect_context::<crate::care::CareUi>();
    let sun_map = expect_context::<crate::sunmap::SunMap>();
    let compass_box = expect_context::<crate::app::CompassBox>();
    let view3d = expect_context::<crate::view3d::View3d>();
    let MoreOpen(more_open) = expect_context::<MoreOpen>();
    let flip = |open: RwSignal<bool>| move || open.update(|o| *o = !*o);

    view! {
        <header class="top-bar" class:caring=move || !design.get() class:housing=move || house.get()
            role="toolbar" aria-label=EN.actions_label>
            <div class="bar-start">
                <DesignButton />
                <crate::floors::FloorSwitch />
            </div>
            <crate::garden::SectionSwitch />
            <div class="bar-end">
                <button class="icon-btn" data-tip=EN.undo aria-label=EN.undo disabled=move || !can_undo.get()
                    on:click=move |_| state.update(|s| { s.undo(now()); })>{icon(Icon::Undo)}</button>
                <button class="icon-btn" data-tip=EN.redo aria-label=EN.redo disabled=move || !can_redo.get()
                    on:click=move |_| state.update(|s| { s.redo(now()); })>{icon(Icon::Redo)}</button>
                <span class="bar-sep"></span>
                <Show when=move || !design.get()>
                    {bar_button(OnPhones::Bar, Icon::Calendar, EN.week_title, EN.week_title,
                        move || Some(care.week_open.get()), flip(care.week_open))}
                    {bar_button(OnPhones::Bar, Icon::Bottle, EN.products_button, EN.products_button,
                        move || Some(care.products_open.get()), flip(care.products_open))}
                </Show>
                {bar_button(OnPhones::Menu, Icon::Sun, EN.sun_short, EN.sun_map, move || Some(sun_map.on.get()),
                    move || crate::sunmap::toggle(sun_map, state, compass_box))}
                <Show when=move || design.get()>
                    {bar_button(OnPhones::Menu, Icon::Layers, EN.layers, EN.layers,
                        move || Some(layers_open.get()), flip(layers_open))}
                </Show>
                {bar_button(OnPhones::MenuInCare, Icon::List, EN.list_short, EN.list_title,
                    move || Some(list_open.get()), flip(list_open))}
                {bar_button(OnPhones::Menu, Icon::Printer, EN.print, EN.print,
                    move || Some(print_open.get()), flip(print_open))}
                {bar_button(OnPhones::MenuInCareOrTight, Icon::Cube, EN.view_3d_short, EN.view_3d, || None,
                    move || crate::view3d::open_3d(view3d, state))}
                <button id=MORE_ID class="icon-btn" data-tip=EN.more aria-label=EN.more aria-haspopup="menu"
                    aria-expanded=move || more_open.get().to_string()
                    on:click=move |_| more_open.update(|o| *o = !*o)>{icon(Icon::More)}</button>
            </div>
        </header>
    }
}
