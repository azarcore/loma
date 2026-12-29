//! Phones: the tools along the bottom, in named groups. A group opens a sheet
//! with its tools. Only narrow windows show it (see style.css).

use leptos::ev;
use leptos::prelude::*;
use loma_editor::strings::EN;
use loma_editor::tool_list::{GroupId, ToolGroup, ToolId, is_current, select_entry};
use wasm_bindgen::JsCast;

use crate::icons::tool_icon;
use crate::tool_panel::{catalog_row, current_groups, current_tool, pick_tool, tool_row};

/// The group whose sheet is open.
#[derive(Clone, Copy)]
pub struct ToolSheet(pub RwSignal<Option<GroupId>>);

/// The tool whose picture stands for the whole group.
fn face(id: GroupId) -> ToolId {
    match id {
        GroupId::Ground => ToolId::Bed,
        GroupId::Lines => ToolId::Path,
        GroupId::Things => ToolId::Plant,
        GroupId::Notes => ToolId::Text,
        GroupId::Openings => ToolId::HouseWall,
        GroupId::Rooms => ToolId::Room,
    }
}

fn focus(selector: &str) {
    if let Some(el) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.query_selector(selector).ok().flatten())
        .and_then(|e| e.dyn_into::<web_sys::HtmlElement>().ok())
    {
        let _ = el.focus();
    }
}

/// Close the sheet and put the keyboard back on its group.
pub fn close_sheet(open: RwSignal<Option<GroupId>>) {
    focus(".phone-bar button[aria-expanded=true]");
    open.set(None);
}

#[component]
pub fn PhoneBar() -> impl IntoView {
    let ToolSheet(open) = expect_context::<ToolSheet>();
    let current = current_tool();
    let groups = current_groups();
    let select = select_entry();
    let is_select = {
        let select = select.clone();
        move || is_current(&current.get(), &select)
    };
    let owner = Owner::current();
    let group_button = move |g: ToolGroup| {
        let (id, tools) = (g.id, g.tools);
        let holds = move || {
            let tool = current.get();
            tools.iter().any(|t| is_current(&tool, t))
        };
        view! {
            <button aria-haspopup="true" aria-expanded=move || (open.get() == Some(id)).to_string()
                aria-label=g.label class:current=holds
                on:click=move |e: ev::MouseEvent| {
                    open.update(|o| *o = (*o != Some(id)).then_some(id));
                    // opened with the keyboard: go on in the sheet
                    if e.detail() == 0 && open.get_untracked().is_some() {
                        request_animation_frame(|| focus(".phone-sheet button"));
                    }
                }>
                {tool_icon(face(id))}<span>{g.short}</span>
            </button>
        }
    };
    let sheet = move || {
        let id = open.get()?;
        let group = groups.get().into_iter().find(|g| g.id == id)?;
        let rows = group
            .tools
            .into_iter()
            .map(|t| tool_row(t, current))
            .collect_view();
        Some(view! {
            <div class="phone-backdrop" on:click=move |_| open.set(None)></div>
            // any of its rows closes it, once the row has done its work
            <div class="phone-sheet" role="group" aria-label=group.label on:click=move |e: ev::MouseEvent| {
                let on_row = e
                    .target()
                    .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
                    .is_some_and(|el| el.closest("button").ok().flatten().is_some());
                if on_row {
                    if e.detail() == 0 { close_sheet(open) } else { open.set(None) }
                }
            }>
                <h2>{group.label}</h2>
                {(id == GroupId::Things).then(catalog_row)}
                {rows}
            </div>
        })
    };
    view! {
        <div class="phone-tools">
            {sheet}
            <nav class="phone-bar" aria-label=EN.tools_label>
                <button aria-label=select.label class:current=is_select.clone()
                    aria-pressed=move || is_select().to_string()
                    on:click=move |_| {
                        open.set(None);
                        if let Some(owner) = &owner {
                            owner.with(|| pick_tool(&select));
                        }
                    }>
                    {tool_icon(ToolId::Select)}<span>{select.label}</span>
                </button>
                {move || groups.get().into_iter().map(group_button).collect_view()}
            </nav>
        </div>
    }
}
