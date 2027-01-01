//! Line icons on a 20×20 grid, one pen weight, and samples of the materials
//! the ground tools draw with. Loma's own drawings.

use leptos::prelude::*;
use loma_editor::tool_list::ToolId;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Select,
    Stairs,
    Roof,
    Fence,
    Wall,
    Hedge,
    Structure,
    Plant,
    Leaf,
    Undo,
    Redo,
    Duplicate,
    Delete,
    Close,
    List,
    Printer,
    Text,
    Dimension,
    Measure,
    Layers,
    Front,
    Back,
    Forward,
    Backward,
    AlignLeft,
    AlignCenterX,
    AlignRight,
    AlignTop,
    AlignCenterY,
    AlignBottom,
    Eye,
    EyeOff,
    Lock,
    Unlock,
    Plus,
    Door,
    Window,
    Room,
    FillRoom,
    InteriorWall,
    Sofa,
    Calendar,
    Bottle,
    Pencil,
    Search,
    Sun,
    Cube,
    Check,
    More,
    Collapse,
}

fn body(icon: Icon) -> AnyView {
    match icon {
        Icon::Select => view! { <path d="M5 3l10 7.4-4.5.9 2.4 4.8-2 1-2.4-4.9L5 15.2z" /> }.into_any(),
        Icon::Fence => view! { <path d="M3 8h14M3 12.5h14M5.5 5v11M10 5v11M14.5 5v11" /> }.into_any(),
        Icon::Wall => view! { <path d="M3 5.5h14v9H3zM3 10h14M8 5.5V10M12.5 5.5V10M5.5 10v4.5M10.5 10v4.5" /> }.into_any(),
        Icon::Hedge => view! { <path d="M3 15.5V11a2.4 2.4 0 0 1 4.7-1 2.4 2.4 0 0 1 4.6 0A2.4 2.4 0 0 1 17 11v4.5z" /> }.into_any(),
        Icon::Structure => view! { <path d="M3 9.5L10 4l7 5.5M5 8.5v8h10v-8M8.5 16.5V12h3v4.5" /> }.into_any(),
        Icon::Plant => view! { <path d="M10 17v-6.5M10 10.5C10 6.5 7.5 4.5 3.5 4.5c0 4 2.5 6 6.5 6zM10 12.5c0-3 2-5 6.5-5 0 3.5-2.5 5-6.5 5z" /> }.into_any(),
        Icon::Leaf => view! { <path d="M4 16C3 8 8 4 16.5 3.5 17 12 12 17 5.5 14.5M4 16.5C6 12 8.5 9.5 12 8" /> }.into_any(),
        Icon::Undo => view! { <path d="M7 4L3.5 7.5 7 11M3.5 7.5h8.5a4.25 4.25 0 0 1 0 8.5H8" /> }.into_any(),
        Icon::Redo => view! { <path d="M13 4l3.5 3.5L13 11M16.5 7.5H8a4.25 4.25 0 0 0 0 8.5h4" /> }.into_any(),
        Icon::Duplicate => view! { <path d="M7 7h10v10H7zM13 4V3H3v10h1" /> }.into_any(),
        Icon::Delete => view! { <path d="M3.5 5.5h13M8 5.5V3h4v2.5M5 5.5l.8 11.5h8.4L15 5.5M8.5 9v4.5M11.5 9v4.5" /> }.into_any(),
        Icon::Close => view! { <path d="M5 5l10 10M15 5L5 15" /> }.into_any(),
        Icon::List => view! { <path d="M7.5 5H17M7.5 10H17M7.5 15H17M3.5 5h.01M3.5 10h.01M3.5 15h.01" /> }.into_any(),
        Icon::Printer => view! { <path d="M6 7V3h8v4M6 14H3V7h14v7h-3M6 11.5h8V17H6z" /> }.into_any(),
        Icon::Text => view! { <path d="M4 6V4h12v2M10 4v12M7.5 16h5" /> }.into_any(),
        Icon::Dimension => view! { <path d="M3 5v10M17 5v10M3 10h14M6 7.5L3.5 10 6 12.5M14 7.5l2.5 2.5-2.5 2.5" /> }.into_any(),
        Icon::Measure => view! { <path d="M3 13.5L13.5 3 17 6.5 6.5 17zM6 10.5l1.5 1.5M8.5 8l2 2M11 5.5L12.5 7" /> }.into_any(),
        Icon::Layers => view! { <path d="M10 3l7 4-7 4-7-4zM3 10.5l7 4 7-4M3 13.7l7 4 7-4" /> }.into_any(),
        Icon::Front => view! { <path d="M3 9h3.5M3 9v8h8v-3.5" /><path d="M7 3h10v10H7z" fill="currentColor" /> }.into_any(),
        Icon::Back => view! { <path d="M3 7h10v10H3z" /><path d="M7 7V3h10v10h-4" stroke-dasharray="1.5 2.5" /> }.into_any(),
        Icon::Forward => view! { <path d="M10 14V4M6 8l4-4 4 4M4 17h12" /> }.into_any(),
        Icon::Backward => view! { <path d="M10 6v10M6 12l4 4 4-4M4 3h12" /> }.into_any(),
        Icon::AlignLeft => view! { <path d="M3 3v14M6.5 5h10v3.5h-10zM6.5 11.5h6V15h-6z" /> }.into_any(),
        Icon::AlignCenterX => view! { <path d="M10 3v2M10 8.5v3M10 15v2M4 5h12v3.5H4zM6.5 11.5h7V15h-7z" /> }.into_any(),
        Icon::AlignRight => view! { <path d="M17 3v14M3.5 5h10v3.5h-10zM7.5 11.5h6V15h-6z" /> }.into_any(),
        Icon::AlignTop => view! { <path d="M3 3h14M5 6.5h3.5v10H5zM11.5 6.5H15v6h-3.5z" /> }.into_any(),
        Icon::AlignCenterY => view! { <path d="M3 10h2M8.5 10h3M15 10h2M5 4h3.5v12H5zM11.5 6.5H15v7h-3.5z" /> }.into_any(),
        Icon::AlignBottom => view! { <path d="M3 17h14M5 3.5h3.5v10H5zM11.5 7.5H15v6h-3.5z" /> }.into_any(),
        Icon::Eye => view! { <path d="M2.75 10S5.5 5 10 5s7.25 5 7.25 5-2.75 5-7.25 5-7.25-5-7.25-5z" /><circle cx="10" cy="10" r="2" /> }.into_any(),
        Icon::EyeOff => view! { <path d="M3.5 3.5l13 13M8 5.3a7 7 0 0 1 2-.3c4.5 0 7.25 5 7.25 5a12 12 0 0 1-2 2.5M5.3 6.7A12 12 0 0 0 2.75 10S5.5 15 10 15a7 7 0 0 0 3-.7" /> }.into_any(),
        Icon::Lock => view! { <path d="M4.5 9h11v8h-11zM7 9V6a3 3 0 0 1 6 0v3" /> }.into_any(),
        Icon::Unlock => view! { <path d="M4.5 9h11v8h-11zM7 9V6a3 3 0 0 1 5.8-1" /> }.into_any(),
        Icon::Plus => view! { <path d="M10 4v12M4 10h12" /> }.into_any(),
        Icon::Door => view! { <path d="M3 16h2.5M14.5 16H17M5.5 16V5.5M5.5 5.5A10 10 0 0 1 14.5 16" /> }.into_any(),
        Icon::Window => view! { <path d="M3 7h14v6H3zM3 10h14" /> }.into_any(),
        Icon::Room => view! { <path d="M11.5 17H17V3H3v14h4.5" /> }.into_any(),
        Icon::FillRoom => view! { <path d="M3 3h14v14H3zM3 10l7-7M3 17L17 3M10 17l7-7" /> }.into_any(),
        Icon::InteriorWall => view! { <path d="M3 3h14v14H3zM10 3v8.5" /> }.into_any(),
        Icon::Stairs => view! { <path d="M3 17h14V4h-3.5v3.25H10v3.25H6.5v3.25H3z" /> }.into_any(),
        Icon::Roof => view! { <path d="M2.5 11L10 4l7.5 7M5 9v8h10V9" /> }.into_any(),
        Icon::Sofa => view! { <path d="M5 9V6.5A1.5 1.5 0 0 1 6.5 5h7A1.5 1.5 0 0 1 15 6.5V9M3 9h2.5v3.5h9V9H17v6.5H3z" /> }.into_any(),
        Icon::Calendar => view! { <path d="M3.5 5h13v12h-13zM3.5 8.5h13M7 3v3.5M13 3v3.5M7 12h2M11 12h2" /> }.into_any(),
        Icon::Bottle => view! { <path d="M8 3h4M8.5 3v3.5L6 9.5V17h8V9.5l-2.5-3V3M6 12h8" /> }.into_any(),
        Icon::Pencil => view! { <path d="M3.5 16.5l.8-3.5L13.5 3.8l2.7 2.7L7 15.7zM11.5 5.8l2.7 2.7" /> }.into_any(),
        Icon::Search => view! { <circle cx="8.7" cy="8.7" r="5.2" /><path d="M12.5 12.5L17 17" /> }.into_any(),
        Icon::Sun => view! { <circle cx="10" cy="10" r="3.2" /><path d="M10 2.75V4M10 16v1.25M2.75 10H4M16 10h1.25M4.9 4.9l.9.9M14.2 14.2l.9.9M4.9 15.1l.9-.9M14.2 5.8l.9-.9" /> }.into_any(),
        Icon::Cube => view! { <path d="M10 3l6.5 3.5v7L10 17l-6.5-3.5v-7zM10 10l6.5-3.5M10 10v7M10 10L3.5 6.5" /> }.into_any(),
        Icon::Check => view! { <path d="M4 10.5l4 4 8-9" /> }.into_any(),
        Icon::More => view! { <circle cx="4.5" cy="10" r="1.3" fill="currentColor" stroke="none" /><circle cx="10" cy="10" r="1.3" fill="currentColor" stroke="none" /><circle cx="15.5" cy="10" r="1.3" fill="currentColor" stroke="none" /> }.into_any(),
        Icon::Collapse => view! { <path d="M10 5l-5 5 5 5M15.5 5l-5 5 5 5" /> }.into_any(),
    }
}

pub fn icon(icon: Icon) -> impl IntoView {
    view! {
        <svg class="icon" viewBox="0 0 20 20" width="20" height="20" fill="none" stroke="currentColor"
            stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            {body(icon)}
        </svg>
    }
}

/// A sample of what a ground tool draws, in the plan's own colours.
fn sample(id: ToolId) -> Option<AnyView> {
    let free = "M4.5 4.5C8 1.5 15 2.5 17 7s-.5 9.5-5 10-8.5 0-9-5 .2-6 1.5-7.5z";
    Some(match id {
        ToolId::Plot => view! {
            <path d="M3 3.5h14v13H3z" fill="var(--plot)" stroke-dasharray="3 2" />
        }
        .into_any(),
        ToolId::Bed => view! { <path d=free fill="var(--g-soil)" /> }.into_any(),
        ToolId::RectBed => view! { <path d="M3 5h14v10H3z" fill="var(--g-soil)" /> }.into_any(),
        ToolId::Lawn => view! { <ellipse cx="10" cy="10" rx="7.3" ry="5.5" fill="var(--g-lawn)" /> }.into_any(),
        ToolId::Paving => view! {
            <path d="M3 4h14v12H3z" fill="var(--g-paving)" />
            <path d="M3 10h14M10 4v6M6.5 10v6M13.5 10v6" stroke-width="0.8" />
        }
        .into_any(),
        ToolId::Gravel => view! {
            <path d=free fill="var(--g-gravel)" />
            <path d="M7 8h.01M11 6.5h.01M13.5 10h.01M9.5 11h.01M6.5 12.5h.01M12 14h.01" stroke-width="1.8" />
        }
        .into_any(),
        ToolId::Water => view! {
            <ellipse cx="10" cy="10" rx="7.3" ry="5.5" fill="var(--g-water)" />
            <ellipse cx="10" cy="10" rx="4.5" ry="3" stroke="var(--g-water-line)" />
        }
        .into_any(),
        ToolId::Path => view! {
            <path d="M3 16.5C4 9 10 11.5 11 3.5h5.5C16 13 9 11 8.5 16.5z" fill="var(--g-path)" />
        }
        .into_any(),
        _ => return None,
    })
}

/// The picture beside a tool's name.
pub fn tool_icon(id: ToolId) -> AnyView {
    if let Some(sample) = sample(id) {
        return view! {
            <svg class="icon sample" viewBox="0 0 20 20" width="20" height="20" fill="none"
                stroke="var(--plan-ink)" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round"
                aria-hidden="true">{sample}</svg>
        }
        .into_any();
    }
    let symbol = match id {
        ToolId::Fence => Icon::Fence,
        ToolId::Wall | ToolId::HouseWall => Icon::Wall,
        ToolId::Hedge => Icon::Hedge,
        ToolId::Plant => Icon::Plant,
        ToolId::Structure => Icon::Structure,
        ToolId::Text => Icon::Text,
        ToolId::Dimension => Icon::Dimension,
        ToolId::Measure => Icon::Measure,
        ToolId::InteriorWall => Icon::InteriorWall,
        ToolId::Door => Icon::Door,
        ToolId::Window => Icon::Window,
        ToolId::Room => Icon::Room,
        ToolId::FillRoom => Icon::FillRoom,
        ToolId::Stairs => Icon::Stairs,
        ToolId::Roof => Icon::Roof,
        ToolId::Furniture => Icon::Sofa,
        _ => Icon::Select,
    };
    icon(symbol).into_any()
}
