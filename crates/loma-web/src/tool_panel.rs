//! The tools, down the left side, each with its name and its key.

use leptos::prelude::*;
use loma_editor::state::EditorState;
use loma_editor::strings::EN;
use loma_editor::tool_list::{
    ToolAction, ToolEntry, ToolGroup, ToolId, is_current, select_entry, tool_groups,
};
use loma_editor::tools::ToolKind;
use loma_editor::workspace::PanelSize;

use crate::app::{LastPlant, now};
use crate::icons::{Icon, icon, tool_icon};
use crate::workspace::Workspace;

/// Pick the tool behind `entry`.
pub fn pick_tool(entry: &ToolEntry) {
    let state = expect_context::<RwSignal<EditorState>>();
    let tool = match (&entry.action, entry.id) {
        (ToolAction::OpenCatalog, _) => {
            crate::catalog::focus_search(expect_context::<crate::catalog::CatalogOpen>().0);
            return;
        }
        // whichever plant was picked last
        (_, ToolId::Plant) => ToolKind::Plant(expect_context::<LastPlant>().0.get_untracked()),
        (ToolAction::Use(tool), _) => tool.clone(),
    };
    state.update(|s| s.switch_tool(tool, now()));
}

/// The tool in use.
pub fn current_tool() -> Memo<ToolKind> {
    let state = expect_context::<RwSignal<EditorState>>();
    Memo::new(move |_| state.with(|s| s.tool().clone()))
}

/// The groups of the part being worked on.
pub fn current_groups() -> Memo<Vec<ToolGroup>> {
    let state = expect_context::<RwSignal<EditorState>>();
    let LastPlant(plant) = expect_context::<LastPlant>();
    let part = Memo::new(move |_| state.with(|s| s.part()));
    Memo::new(move |_| tool_groups(part.get(), &plant.get_untracked()))
}

pub fn tool_row(entry: ToolEntry, current: Memo<ToolKind>) -> impl IntoView {
    let tip = match entry.key {
        Some(key) => format!("{}  {key}", entry.label),
        None => entry.label.to_string(),
    };
    let owner = Owner::current();
    let (label, key, id) = (entry.label, entry.key, entry.id);
    let shown = entry.clone();
    view! {
        <button class="tool-row" aria-pressed=move || is_current(&current.get(), &shown).to_string()
            aria-label=label aria-keyshortcuts=key.map(String::from) data-tip=tip
            on:click=move |_| if let Some(owner) = &owner { owner.with(|| pick_tool(&entry)) }>
            {tool_icon(id)}<span class="label">{label}</span>
            {key.map(|k| view! { <kbd>{k.to_string()}</kbd> })}
        </button>
    }
}

/// The catalog's row: `/` opens it too.
pub fn catalog_row() -> impl IntoView {
    let state = expect_context::<RwSignal<EditorState>>();
    let crate::catalog::CatalogOpen(open) = expect_context::<crate::catalog::CatalogOpen>();
    // the panel also shows while the plant tool is on
    let shown = move || open.get() || state.with(|s| matches!(s.tool(), ToolKind::Plant(_)));
    view! {
        <button class="tool-row" aria-pressed=move || shown().to_string() aria-label=EN.catalog
            aria-keyshortcuts="/" data-tip=format!("{}  /", EN.catalog)
            on:click=move |_| if untrack(shown) {
                crate::catalog::close_catalog(open, state);
            } else {
                crate::catalog::focus_search(open);
            }>
            {icon(Icon::Search)}<span class="label">{EN.catalog}</span><kbd>"/"</kbd>
        </button>
    }
}

fn group_view(group: ToolGroup, current: Memo<ToolKind>) -> impl IntoView {
    let workspace = expect_context::<Workspace>();
    let id = group.id;
    let folded = Memo::new(move |_| workspace.folds.with(|f| f.contains(&id)));
    let tools = group.tools.clone();
    // a folded group still says when its tool is the one in use
    let in_use = move || {
        let tool = current.get();
        let entry = folded
            .get()
            .then(|| tools.iter().find(|t| is_current(&tool, t)));
        entry.flatten().map(|t| t.label)
    };
    let rows = group
        .tools
        .into_iter()
        .map(|t| tool_row(t, current))
        .collect_view();
    view! {
        <section class="tool-group" class:folded=move || folded.get()>
            <button class="group-head" aria-expanded=move || (!folded.get()).to_string()
                on:click=move |_| workspace.toggle_fold(id)>
                <span class="group-name">{group.label}</span>
                <span class="group-tool">{in_use}</span>
                <span class="chevron" aria-hidden="true"></span>
            </button>
            <div class="group-tools" role="group" aria-label=group.label>{rows}</div>
        </section>
    }
}

#[component]
pub fn ToolPanel() -> impl IntoView {
    let workspace = expect_context::<Workspace>();
    let current = current_tool();
    let groups = current_groups();
    let size = workspace.panel;
    let resize = move |_| {
        workspace.set_panel(if size.get_untracked() == PanelSize::Full {
            PanelSize::Shrunk
        } else {
            PanelSize::Full
        });
    };
    let resize_name = move || {
        if size.get() == PanelSize::Full {
            EN.shrink_tools
        } else {
            EN.widen_tools
        }
    };
    view! {
        <Show when=move || size.get() != PanelSize::Hidden>
            <nav class="tool-panel" class:shrunk=move || size.get() == PanelSize::Shrunk aria-label=EN.tools_label>
                <div class="tool-top">
                    {catalog_row()}
                    {tool_row(select_entry(), current)}
                </div>
                <div class="tool-scroll">
                    {move || groups.get().into_iter().map(|g| group_view(g, current)).collect_view()}
                </div>
                <div class="tool-foot">
                    <button class="icon-btn resize-tools" aria-label=resize_name data-tip=resize_name on:click=resize>
                        {icon(Icon::Collapse)}
                    </button>
                    <button class="hide-tools" on:click=move |_| workspace.set_panel(PanelSize::Hidden)>
                        {EN.hide_tools}
                    </button>
                </div>
            </nav>
        </Show>
    }
}

/// On the plan's corner while the panel is hidden.
#[component]
pub fn ShowTools() -> impl IntoView {
    let workspace = expect_context::<Workspace>();
    view! {
        <Show when=move || workspace.panel.get() == PanelSize::Hidden>
            <button class="show-tools" on:click=move |_| workspace.set_panel(PanelSize::Full)>
                {icon(Icon::Pencil)}{EN.show_tools}
            </button>
        </Show>
    }
}
