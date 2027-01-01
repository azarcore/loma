//! The tools a person can pick, in their fixed groups. The order never
//! changes, so a tool is always found in the same place.

use loma_core::model::{AreaType, LinearKind, PlantDef, StructureKind};

use crate::catalog::{HouseTool, house_tool};
use crate::part::Part;
use crate::strings::EN;
use crate::tools::{DrawTarget, LineTarget, ToolKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolId {
    Select,
    Plot,
    Bed,
    RectBed,
    Lawn,
    Paving,
    Gravel,
    Water,
    Path,
    Fence,
    Wall,
    Hedge,
    Plant,
    Structure,
    Text,
    Dimension,
    Measure,
    HouseWall,
    InteriorWall,
    Door,
    Window,
    Room,
    FillRoom,
    Stairs,
    Roof,
    Furniture,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupId {
    Ground,
    Lines,
    Things,
    Notes,
    Openings,
    Rooms,
}

/// What picking a tool does.
#[derive(Clone, Debug, PartialEq)]
pub enum ToolAction {
    Use(ToolKind),
    /// Furniture: which piece is chosen in the catalog.
    OpenCatalog,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ToolEntry {
    pub id: ToolId,
    pub label: &'static str,
    pub key: Option<char>,
    pub action: ToolAction,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ToolGroup {
    pub id: GroupId,
    pub label: &'static str,
    /// The one word phones have room for.
    pub short: &'static str,
    pub tools: Vec<ToolEntry>,
}

fn entry(id: ToolId, label: &'static str, key: char, tool: ToolKind) -> ToolEntry {
    ToolEntry {
        id,
        label,
        key: Some(key),
        action: ToolAction::Use(tool),
    }
}

pub fn select_entry() -> ToolEntry {
    entry(ToolId::Select, EN.tool_select, 'V', ToolKind::Select)
}

fn notes() -> ToolGroup {
    use ToolId as T;
    ToolGroup {
        id: GroupId::Notes,
        label: EN.group_notes,
        short: EN.group_notes,
        tools: vec![
            entry(T::Text, EN.tool_text, 'T', ToolKind::Text),
            entry(T::Dimension, EN.tool_dimension, 'D', ToolKind::Dimension),
            entry(T::Measure, EN.tool_measure, 'M', ToolKind::Measure),
        ],
    }
}

fn garden(plant: &PlantDef) -> Vec<ToolGroup> {
    use ToolId as T;
    let area = |t| DrawTarget::Area(t);
    let line = |kind, thickness, height| {
        ToolKind::Polyline(LineTarget::Linear {
            kind,
            thickness,
            height,
        })
    };
    let shed = DrawTarget::Structure(StructureKind::Shed);
    vec![
        ToolGroup {
            id: GroupId::Ground,
            label: EN.group_ground,
            short: EN.group_ground,
            tools: vec![
                entry(
                    T::Plot,
                    EN.tool_plot,
                    'K',
                    ToolKind::Polygon(DrawTarget::Plot),
                ),
                entry(
                    T::Bed,
                    EN.tool_bed,
                    'B',
                    ToolKind::Polygon(area(AreaType::Bed)),
                ),
                entry(
                    T::RectBed,
                    EN.tool_bed_rect,
                    'R',
                    ToolKind::Rect(area(AreaType::Bed)),
                ),
                entry(
                    T::Lawn,
                    EN.tool_lawn,
                    'E',
                    ToolKind::Ellipse(area(AreaType::Lawn)),
                ),
                entry(
                    T::Paving,
                    EN.tool_paving,
                    'A',
                    ToolKind::Rect(area(AreaType::Paving)),
                ),
                entry(
                    T::Gravel,
                    EN.tool_gravel,
                    'X',
                    ToolKind::Polygon(area(AreaType::Gravel)),
                ),
                entry(
                    T::Water,
                    EN.tool_water,
                    'O',
                    ToolKind::Ellipse(area(AreaType::Water)),
                ),
            ],
        },
        ToolGroup {
            id: GroupId::Lines,
            label: EN.group_lines,
            short: EN.group_lines,
            tools: vec![
                entry(
                    T::Path,
                    EN.tool_path,
                    'P',
                    ToolKind::Polyline(LineTarget::Path { width: 900.0 }),
                ),
                entry(
                    T::Fence,
                    EN.tool_fence,
                    'F',
                    line(LinearKind::Fence, 50.0, 1800.0),
                ),
                entry(
                    T::Wall,
                    EN.tool_wall,
                    'W',
                    line(LinearKind::Wall, 200.0, 1800.0),
                ),
                entry(
                    T::Hedge,
                    EN.tool_hedge,
                    'H',
                    line(LinearKind::Hedge, 600.0, 1500.0),
                ),
            ],
        },
        ToolGroup {
            id: GroupId::Things,
            label: EN.group_things,
            short: EN.group_things_short,
            tools: vec![
                entry(T::Plant, EN.tool_plant, 'G', ToolKind::Plant(plant.clone())),
                entry(T::Structure, EN.tool_structure, 'S', ToolKind::Rect(shed)),
            ],
        },
        notes(),
    ]
}

fn house() -> Vec<ToolGroup> {
    use HouseTool as H;
    use ToolId as T;
    vec![
        ToolGroup {
            id: GroupId::Openings,
            label: EN.group_openings,
            short: EN.group_openings_short,
            tools: vec![
                entry(
                    T::HouseWall,
                    EN.house_ext_wall,
                    'W',
                    house_tool(H::ExteriorWall),
                ),
                entry(
                    T::InteriorWall,
                    EN.house_int_wall,
                    'I',
                    house_tool(H::InteriorWall),
                ),
                entry(T::Door, EN.house_door, 'O', house_tool(H::Door)),
                entry(T::Window, EN.house_window, 'N', house_tool(H::Window)),
            ],
        },
        ToolGroup {
            id: GroupId::Rooms,
            label: EN.group_rooms,
            short: EN.group_rooms_short,
            tools: vec![
                entry(T::Room, EN.house_room, 'R', house_tool(H::Room)),
                entry(
                    T::FillRoom,
                    EN.house_fill_room,
                    'F',
                    house_tool(H::FillRoom),
                ),
                entry(T::Stairs, EN.kind_stairs, 'S', house_tool(H::Stairs)),
                entry(T::Roof, EN.kind_roof, 'P', house_tool(H::Roof)),
                ToolEntry {
                    id: T::Furniture,
                    label: EN.tool_furniture,
                    key: None,
                    action: ToolAction::OpenCatalog,
                },
            ],
        },
        notes(),
    ]
}

/// The tools for the part being worked on. `plant` is what the plant tool places.
pub fn tool_groups(part: Part, plant: &PlantDef) -> Vec<ToolGroup> {
    match part {
        Part::Garden => garden(plant),
        Part::House => house(),
    }
}

/// The tool behind a letter key (upper case).
pub fn tool_for_key(part: Part, plant: &PlantDef, key: char) -> Option<ToolKind> {
    std::iter::once(select_entry())
        .chain(tool_groups(part, plant).into_iter().flat_map(|g| g.tools))
        .find(|t| t.key == Some(key))
        .and_then(|t| match t.action {
            ToolAction::Use(tool) => Some(tool),
            ToolAction::OpenCatalog => None,
        })
}

/// True when `tool` is what `entry` picks, whichever plant or piece of
/// furniture it holds.
pub fn is_current(tool: &ToolKind, entry: &ToolEntry) -> bool {
    match (tool, &entry.action) {
        (ToolKind::Plant(_), ToolAction::Use(ToolKind::Plant(_)))
        | (ToolKind::Furniture(_), ToolAction::OpenCatalog) => true,
        (tool, ToolAction::Use(own)) => tool == own,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{HouseTool, builtin_plants, furniture, house_tool};

    /// A group's names, and its tools' names and keys.
    type Row = (String, String, Vec<(String, Option<char>)>);

    fn plant() -> PlantDef {
        builtin_plants()[0].clone()
    }

    fn listed(part: Part) -> Vec<Row> {
        tool_groups(part, &plant())
            .into_iter()
            .map(|g| {
                let tools = g.tools.iter().map(|t| (t.label.to_string(), t.key));
                (g.label.to_string(), g.short.to_string(), tools.collect())
            })
            .collect()
    }

    fn row(label: &str, short: &str, tools: &[(&str, Option<char>)]) -> Row {
        let tools = tools.iter().map(|(n, k)| (n.to_string(), *k)).collect();
        (label.into(), short.into(), tools)
    }

    #[test]
    fn every_tool_of_today_is_in_a_group() {
        let notes = row(
            "Notes",
            "Notes",
            &[
                ("Text", Some('T')),
                ("Dimension", Some('D')),
                ("Measure", Some('M')),
            ],
        );
        assert_eq!(
            listed(Part::Garden),
            vec![
                row(
                    "Ground",
                    "Ground",
                    &[
                        ("Plot", Some('K')),
                        ("Bed", Some('B')),
                        ("Rectangular bed", Some('R')),
                        ("Lawn", Some('E')),
                        ("Paving", Some('A')),
                        ("Gravel", Some('X')),
                        ("Water", Some('O')),
                    ],
                ),
                row(
                    "Lines",
                    "Lines",
                    &[
                        ("Path", Some('P')),
                        ("Fence", Some('F')),
                        ("Wall", Some('W')),
                        ("Hedge", Some('H')),
                    ],
                ),
                row(
                    "Plants and structures",
                    "Plants",
                    &[("Plant", Some('G')), ("Structure", Some('S'))],
                ),
                notes.clone(),
            ]
        );
        assert_eq!(
            listed(Part::House),
            vec![
                row(
                    "Walls and openings",
                    "Walls",
                    &[
                        ("House wall", Some('W')),
                        ("Interior wall", Some('I')),
                        ("Door", Some('O')),
                        ("Window", Some('N')),
                    ],
                ),
                row(
                    "Rooms and furniture",
                    "Rooms",
                    &[
                        ("Room", Some('R')),
                        ("Fill room", Some('F')),
                        ("Stairs", Some('S')),
                        ("Roof", Some('P')),
                        ("Furniture", None)
                    ],
                ),
                notes,
            ]
        );
    }

    #[test]
    fn keys_are_unique_within_a_part() {
        for part in [Part::Garden, Part::House] {
            let mut keys: Vec<char> = tool_groups(part, &plant())
                .iter()
                .flat_map(|g| g.tools.iter().filter_map(|t| t.key))
                .chain(select_entry().key)
                .collect();
            let all = keys.len();
            keys.sort_unstable();
            keys.dedup();
            assert_eq!(keys.len(), all, "{part:?}");
        }
    }

    #[test]
    fn keys_pick_the_same_tool_as_before() {
        let p = plant();
        assert_eq!(
            tool_for_key(Part::Garden, &p, 'W'),
            Some(ToolKind::Polyline(LineTarget::Linear {
                kind: LinearKind::Wall,
                thickness: 200.0,
                height: 1800.0,
            }))
        );
        assert_eq!(
            tool_for_key(Part::House, &p, 'W'),
            Some(house_tool(HouseTool::ExteriorWall))
        );
        assert_eq!(
            tool_for_key(Part::Garden, &p, 'G'),
            Some(ToolKind::Plant(p.clone()))
        );
        assert_eq!(tool_for_key(Part::House, &p, 'V'), Some(ToolKind::Select));
        assert_eq!(tool_for_key(Part::Garden, &p, 'Q'), None);
    }

    #[test]
    fn any_plant_is_the_plant_tool() {
        let all = builtin_plants();
        let find = |part, id| {
            tool_groups(part, &all[0])
                .into_iter()
                .flat_map(|g| g.tools)
                .find(|t| t.id == id)
                .unwrap()
        };
        let plant = find(Part::Garden, ToolId::Plant);
        assert!(is_current(&ToolKind::Plant(all[1].clone()), &plant));
        assert!(!is_current(&ToolKind::Text, &plant));
        let entry = find(Part::House, ToolId::Furniture);
        let sofa = furniture()[0];
        assert!(is_current(&ToolKind::Furniture(sofa), &entry));
        assert!(!is_current(&ToolKind::Select, &entry));
    }
}
