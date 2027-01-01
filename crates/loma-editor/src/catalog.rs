//! Built-in catalog: plants (typical mature spread and height in mm, plus
//! other names people search for) and garden features.

use loma_core::model::{
    AreaType, Color, LinearKind, PlantCategory as C, PlantDef, PlantSymbol as S, StructureKind,
};

use crate::strings::EN;
use crate::tools::{DrawTarget, LineTarget, ToolKind};

/// How the catalog is grouped (chips and headings), in display order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Group {
    Trees,
    FruitTrees,
    Shrubs,
    Perennials,
    Grasses,
    Climbers,
    Edibles,
    Features,
    House,
    Living,
    Dining,
    Bedroom,
    Kitchen,
    Bathroom,
    Office,
}

impl Group {
    pub const ALL: [Group; 15] = [
        Group::Trees,
        Group::FruitTrees,
        Group::Shrubs,
        Group::Perennials,
        Group::Grasses,
        Group::Climbers,
        Group::Edibles,
        Group::Features,
        Group::House,
        Group::Living,
        Group::Dining,
        Group::Bedroom,
        Group::Kitchen,
        Group::Bathroom,
        Group::Office,
    ];

    /// The part of the design this group is used in.
    pub fn part(self) -> crate::part::Part {
        match self {
            Group::House
            | Group::Living
            | Group::Dining
            | Group::Bedroom
            | Group::Kitchen
            | Group::Bathroom
            | Group::Office => crate::part::Part::House,
            _ => crate::part::Part::Garden,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Group::Trees => EN.grp_trees,
            Group::FruitTrees => EN.grp_fruit_trees,
            Group::Shrubs => EN.grp_shrubs,
            Group::Perennials => EN.grp_perennials,
            Group::Grasses => EN.grp_grasses,
            Group::Climbers => EN.grp_climbers,
            Group::Edibles => EN.grp_edibles,
            Group::Features => EN.grp_features,
            Group::House => EN.grp_house,
            Group::Living => EN.grp_living,
            Group::Dining => EN.grp_dining,
            Group::Bedroom => EN.grp_bedroom,
            Group::Kitchen => EN.grp_kitchen,
            Group::Bathroom => EN.grp_bathroom,
            Group::Office => EN.grp_office,
        }
    }
}

/// Garden features that are drawn rather than placed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FeatureId {
    Bed,
    Lawn,
    Paving,
    Gravel,
    Water,
    Path,
    Fence,
    Wall,
    Hedge,
    Shed,
    Greenhouse,
    Pergola,
    RaisedBed,
    Seating,
}

#[derive(Clone, Debug, PartialEq)]
pub enum EntryKind {
    Plant(PlantDef),
    Feature(FeatureId),
    House(HouseTool),
    Furniture(FurnitureDef),
}

/// The house's drawing tools.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HouseTool {
    ExteriorWall,
    InteriorWall,
    Door,
    Window,
    Room,
    FillRoom,
    Stairs,
    Roof,
}

impl HouseTool {
    pub const ALL: [HouseTool; 8] = [
        HouseTool::ExteriorWall,
        HouseTool::InteriorWall,
        HouseTool::Door,
        HouseTool::Window,
        HouseTool::Room,
        HouseTool::FillRoom,
        HouseTool::Stairs,
        HouseTool::Roof,
    ];

    pub fn label(self) -> &'static str {
        match self {
            HouseTool::ExteriorWall => EN.house_ext_wall,
            HouseTool::InteriorWall => EN.house_int_wall,
            HouseTool::Door => EN.house_door,
            HouseTool::Window => EN.house_window,
            HouseTool::Room => EN.house_room,
            HouseTool::FillRoom => EN.house_fill_room,
            HouseTool::Stairs => EN.kind_stairs,
            HouseTool::Roof => EN.kind_roof,
        }
    }
}

/// Wall, door and window defaults (mm).
pub const EXTERIOR_WALL: f64 = 300.0;
pub const INTERIOR_WALL: f64 = 100.0;
pub const WALL_HEIGHT: f64 = 2500.0;
pub const DOOR_WIDTH: f64 = 800.0;
pub const DOOR_HEIGHT: f64 = 2100.0;
pub const WINDOW_WIDTH: f64 = 1200.0;
pub const WINDOW_SILL: f64 = 900.0;
pub const WINDOW_HEAD: f64 = 2100.0;

/// The tool (with its defaults) for a house catalog entry.
pub fn house_tool(t: HouseTool) -> ToolKind {
    use loma_core::model::{DoorStyle, FloorFinish, OpeningKind};
    match t {
        HouseTool::ExteriorWall => ToolKind::Polyline(LineTarget::Wall {
            thickness: EXTERIOR_WALL,
            height: WALL_HEIGHT,
        }),
        HouseTool::InteriorWall => ToolKind::Polyline(LineTarget::Wall {
            thickness: INTERIOR_WALL,
            height: WALL_HEIGHT,
        }),
        HouseTool::Door => ToolKind::Opening {
            kind: OpeningKind::Door {
                style: DoorStyle::Single,
                height: DOOR_HEIGHT,
                flip_hinge: false,
                flip_side: false,
            },
            width: DOOR_WIDTH,
        },
        HouseTool::Window => ToolKind::Opening {
            kind: OpeningKind::Window {
                sill: WINDOW_SILL,
                head: WINDOW_HEAD,
            },
            width: WINDOW_WIDTH,
        },
        HouseTool::Room => ToolKind::Polygon(DrawTarget::Room(FloorFinish::Wood)),
        HouseTool::FillRoom => ToolKind::FillRoom,
        HouseTool::Stairs => ToolKind::Stairs,
        HouseTool::Roof => ToolKind::Roof,
    }
}

/// How a piece of furniture is drawn on the plan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FurnitureSymbol {
    Bed,
    Sofa,
    Armchair,
    Chair,
    Table,
    RoundTable,
    Desk,
    Wardrobe,
    Unit,
    Fridge,
    Cooker,
    Sink,
    Bath,
    Shower,
    Wc,
    Basin,
    Other,
}

/// A piece of furniture the catalog offers, at a typical size (mm).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FurnitureDef {
    pub id: &'static str,
    pub name: &'static str,
    pub group: Group,
    pub width: f64,
    pub depth: f64,
    pub height: f64,
    pub symbol: FurnitureSymbol,
    pub aliases: &'static [&'static str],
}

impl FurnitureDef {
    /// The new object's kind, centred at `at`.
    pub fn kind_at(&self, at: loma_core::geometry::Point) -> loma_core::model::ObjectKind {
        loma_core::model::ObjectKind::Furniture {
            catalog_id: self.id.to_string(),
            center: at,
            width: self.width,
            depth: self.depth,
            height: self.height,
            rotation: 0.0,
        }
    }
}

/// Every built-in piece of furniture, in catalog order.
pub fn furniture() -> Vec<FurnitureDef> {
    use FurnitureSymbol as Y;
    use Group as G;
    let f = |id, name, group, width, depth, height, symbol, aliases| FurnitureDef {
        id,
        name,
        group,
        width,
        depth,
        height,
        symbol,
        aliases,
    };
    vec![
        f(
            "sofa-2",
            "2-seat sofa",
            G::Living,
            1600.,
            900.,
            800.,
            Y::Sofa,
            &["couch", "settee"],
        ),
        f(
            "sofa-3",
            "3-seat sofa",
            G::Living,
            2100.,
            900.,
            800.,
            Y::Sofa,
            &["couch", "settee"],
        ),
        f(
            "armchair",
            "Armchair",
            G::Living,
            850.,
            850.,
            800.,
            Y::Armchair,
            &["chair", "seat"],
        ),
        f(
            "coffee-table",
            "Coffee table",
            G::Living,
            1100.,
            600.,
            450.,
            Y::Table,
            &["table"],
        ),
        f(
            "tv-unit",
            "TV unit",
            G::Living,
            1600.,
            450.,
            500.,
            Y::Unit,
            &["television", "sideboard"],
        ),
        f(
            "bookcase",
            "Bookcase",
            G::Living,
            800.,
            300.,
            1800.,
            Y::Unit,
            &["shelves", "shelf"],
        ),
        f(
            "dining-4",
            "Dining table for 4",
            G::Dining,
            1200.,
            800.,
            750.,
            Y::Table,
            &["table"],
        ),
        f(
            "dining-6",
            "Dining table for 6",
            G::Dining,
            1800.,
            900.,
            750.,
            Y::Table,
            &["table"],
        ),
        f(
            "round-table",
            "Round table",
            G::Dining,
            1000.,
            1000.,
            750.,
            Y::RoundTable,
            &["table"],
        ),
        f(
            "chair",
            "Chair",
            G::Dining,
            450.,
            500.,
            900.,
            Y::Chair,
            &["seat", "dining chair"],
        ),
        f(
            "bed-single",
            "Single bed",
            G::Bedroom,
            900.,
            2000.,
            500.,
            Y::Bed,
            &["bed"],
        ),
        f(
            "bed-double",
            "Double bed",
            G::Bedroom,
            1400.,
            2000.,
            500.,
            Y::Bed,
            &["bed"],
        ),
        f(
            "bed-king",
            "King bed",
            G::Bedroom,
            1500.,
            2000.,
            500.,
            Y::Bed,
            &["bed", "king size"],
        ),
        f(
            "bedside",
            "Bedside table",
            G::Bedroom,
            450.,
            400.,
            550.,
            Y::Unit,
            &["nightstand"],
        ),
        f(
            "wardrobe",
            "Wardrobe",
            G::Bedroom,
            1000.,
            600.,
            2000.,
            Y::Wardrobe,
            &["closet", "cupboard"],
        ),
        f(
            "drawers",
            "Chest of drawers",
            G::Bedroom,
            800.,
            450.,
            800.,
            Y::Unit,
            &["dresser"],
        ),
        f(
            "base-unit",
            "Base unit",
            G::Kitchen,
            600.,
            600.,
            900.,
            Y::Unit,
            &["cupboard", "cabinet", "worktop"],
        ),
        f(
            "tall-unit",
            "Tall unit",
            G::Kitchen,
            600.,
            600.,
            2100.,
            Y::Wardrobe,
            &["larder", "cupboard"],
        ),
        f(
            "fridge",
            "Fridge",
            G::Kitchen,
            600.,
            650.,
            1800.,
            Y::Fridge,
            &["refrigerator", "freezer"],
        ),
        f(
            "cooker",
            "Cooker",
            G::Kitchen,
            600.,
            600.,
            900.,
            Y::Cooker,
            &["oven", "stove", "hob"],
        ),
        f(
            "kitchen-sink",
            "Kitchen sink",
            G::Kitchen,
            1000.,
            600.,
            900.,
            Y::Sink,
            &["sink"],
        ),
        f(
            "island",
            "Kitchen island",
            G::Kitchen,
            1800.,
            900.,
            900.,
            Y::Unit,
            &["island"],
        ),
        f(
            "bath",
            "Bath",
            G::Bathroom,
            1700.,
            700.,
            550.,
            Y::Bath,
            &["bathtub", "tub"],
        ),
        f(
            "shower",
            "Shower",
            G::Bathroom,
            900.,
            900.,
            2000.,
            Y::Shower,
            &["shower tray"],
        ),
        f(
            "wc",
            "Toilet",
            G::Bathroom,
            400.,
            650.,
            800.,
            Y::Wc,
            &["wc", "loo"],
        ),
        f(
            "basin",
            "Basin",
            G::Bathroom,
            500.,
            400.,
            850.,
            Y::Basin,
            &["sink", "washbasin"],
        ),
        f(
            "desk",
            "Desk",
            G::Office,
            1200.,
            600.,
            750.,
            Y::Desk,
            &["table", "workstation"],
        ),
        f(
            "office-chair",
            "Office chair",
            G::Office,
            600.,
            600.,
            1000.,
            Y::Chair,
            &["chair"],
        ),
    ]
}

/// A built-in piece of furniture by id.
pub fn furniture_def(id: &str) -> Option<FurnitureDef> {
    furniture().into_iter().find(|f| f.id == id)
}

/// One thing the catalog offers.
#[derive(Clone, Debug, PartialEq)]
pub struct CatalogEntry {
    pub id: String,
    pub name: String,
    /// Other names people search for.
    pub aliases: Vec<String>,
    pub group: Group,
    pub kind: EntryKind,
}

pub fn group_of(category: C) -> Group {
    match category {
        C::Tree => Group::Trees,
        C::FruitTree => Group::FruitTrees,
        C::Shrub => Group::Shrubs,
        C::Perennial | C::Annual | C::Other => Group::Perennials,
        C::Grass => Group::Grasses,
        C::Climber => Group::Climbers,
        C::Vegetable | C::Herb => Group::Edibles,
    }
}

/// Height given to new structures of each kind (mm).
pub fn structure_height(kind: StructureKind) -> f64 {
    match kind {
        StructureKind::Shed => 2200.0,
        StructureKind::Greenhouse | StructureKind::Pergola => 2400.0,
        StructureKind::RaisedBed => 400.0,
        StructureKind::Furniture => 900.0,
        StructureKind::Other => 2000.0,
    }
}

/// The drawing tool (preset) for a feature.
pub fn feature_tool(f: FeatureId) -> ToolKind {
    let line = |kind, thickness, height| {
        ToolKind::Polyline(LineTarget::Linear {
            kind,
            thickness,
            height,
        })
    };
    let structure = |k| ToolKind::Rect(DrawTarget::Structure(k));
    match f {
        FeatureId::Bed => ToolKind::Polygon(DrawTarget::Area(AreaType::Bed)),
        FeatureId::Lawn => ToolKind::Polygon(DrawTarget::Area(AreaType::Lawn)),
        FeatureId::Paving => ToolKind::Rect(DrawTarget::Area(AreaType::Paving)),
        FeatureId::Gravel => ToolKind::Polygon(DrawTarget::Area(AreaType::Gravel)),
        FeatureId::Water => ToolKind::Ellipse(DrawTarget::Area(AreaType::Water)),
        FeatureId::Path => ToolKind::Polyline(LineTarget::Path { width: 900.0 }),
        FeatureId::Fence => line(LinearKind::Fence, 50.0, 1800.0),
        FeatureId::Wall => line(LinearKind::Wall, 200.0, 1800.0),
        FeatureId::Hedge => line(LinearKind::Hedge, 600.0, 1500.0),
        FeatureId::Shed => structure(StructureKind::Shed),
        FeatureId::Greenhouse => structure(StructureKind::Greenhouse),
        FeatureId::Pergola => structure(StructureKind::Pergola),
        FeatureId::RaisedBed => structure(StructureKind::RaisedBed),
        FeatureId::Seating => structure(StructureKind::Furniture),
    }
}

type Row = (
    &'static str,
    &'static str,
    C,
    f64,
    f64,
    S,
    &'static [&'static str],
);

/// (id, name, category, spread, height, symbol, other names)
const PLANTS: &[Row] = &[
    // trees
    (
        "oak",
        "Oak Tree",
        C::Tree,
        12000.,
        15000.,
        S::Round,
        &["english oak", "quercus"],
    ),
    (
        "birch",
        "Silver Birch",
        C::Tree,
        5000.,
        12000.,
        S::Leafy,
        &["betula"],
    ),
    (
        "apple",
        "Apple Tree",
        C::FruitTree,
        4000.,
        4000.,
        S::Round,
        &["fruit tree", "malus"],
    ),
    (
        "cherry",
        "Ornamental Cherry",
        C::Tree,
        5000.,
        6000.,
        S::Round,
        &["prunus", "flowering cherry", "blossom"],
    ),
    (
        "acer",
        "Japanese Maple",
        C::Tree,
        3000.,
        3000.,
        S::Leafy,
        &["acer", "acer palmatum"],
    ),
    (
        "crab_apple",
        "Crab Apple",
        C::FruitTree,
        4000.,
        5000.,
        S::Round,
        &["malus", "fruit tree"],
    ),
    (
        "rowan",
        "Rowan",
        C::Tree,
        4000.,
        8000.,
        S::Leafy,
        &["mountain ash", "sorbus"],
    ),
    (
        "magnolia",
        "Magnolia",
        C::Tree,
        4000.,
        5000.,
        S::Round,
        &["tulip tree"],
    ),
    (
        "olive",
        "Olive Tree",
        C::FruitTree,
        3000.,
        4000.,
        S::Leafy,
        &["olea", "olea europaea", "fruit tree"],
    ),
    ("holly", "Holly", C::Tree, 3000., 6000., S::Spiky, &["ilex"]),
    (
        "hawthorn",
        "Hawthorn",
        C::Tree,
        4000.,
        6000.,
        S::Round,
        &["may", "crataegus"],
    ),
    // shrubs
    (
        "yew",
        "Yew",
        C::Shrub,
        3000.,
        4000.,
        S::Conifer,
        &["taxus", "topiary"],
    ),
    (
        "box",
        "Box Ball",
        C::Shrub,
        600.,
        600.,
        S::Round,
        &["boxwood", "buxus", "topiary"],
    ),
    (
        "lavender",
        "Lavender",
        C::Shrub,
        600.,
        500.,
        S::Spiky,
        &["lavandula"],
    ),
    (
        "rose",
        "Shrub Rose",
        C::Shrub,
        1200.,
        1200.,
        S::Round,
        &["rosa", "bush rose"],
    ),
    (
        "hydrangea",
        "Hydrangea",
        C::Shrub,
        1500.,
        1500.,
        S::Round,
        &["mophead", "lacecap"],
    ),
    (
        "rosemary",
        "Rosemary",
        C::Shrub,
        900.,
        1000.,
        S::Spiky,
        &["salvia rosmarinus", "herb"],
    ),
    (
        "hazel",
        "Hazel",
        C::Shrub,
        4000.,
        5000.,
        S::Round,
        &["corylus", "cobnut"],
    ),
    (
        "buddleja",
        "Butterfly Bush",
        C::Shrub,
        2500.,
        3000.,
        S::Spiky,
        &["buddleja", "buddleia"],
    ),
    (
        "viburnum",
        "Viburnum",
        C::Shrub,
        2000.,
        2000.,
        S::Round,
        &["snowball bush"],
    ),
    (
        "pittosporum",
        "Pittosporum",
        C::Shrub,
        1500.,
        3000.,
        S::Round,
        &["kohuhu"],
    ),
    (
        "photinia",
        "Photinia",
        C::Shrub,
        2500.,
        3000.,
        S::Leafy,
        &["red robin"],
    ),
    (
        "hebe",
        "Hebe",
        C::Shrub,
        1000.,
        800.,
        S::Round,
        &["veronica"],
    ),
    ("skimmia", "Skimmia", C::Shrub, 1000., 1000., S::Round, &[]),
    (
        "dogwood",
        "Dogwood",
        C::Shrub,
        2000.,
        2000.,
        S::Leafy,
        &["cornus"],
    ),
    // perennials and annuals
    (
        "hosta",
        "Hosta",
        C::Perennial,
        800.,
        500.,
        S::Leafy,
        &["plantain lily"],
    ),
    (
        "salvia",
        "Salvia",
        C::Perennial,
        500.,
        600.,
        S::Spiky,
        &["sage", "meadow sage"],
    ),
    (
        "geranium",
        "Hardy Geranium",
        C::Perennial,
        600.,
        400.,
        S::Round,
        &["cranesbill"],
    ),
    (
        "fern",
        "Fern",
        C::Perennial,
        700.,
        600.,
        S::Leafy,
        &["dryopteris"],
    ),
    (
        "foxglove",
        "Foxglove",
        C::Perennial,
        500.,
        1500.,
        S::Spiky,
        &["digitalis"],
    ),
    (
        "echinacea",
        "Coneflower",
        C::Perennial,
        500.,
        900.,
        S::Star,
        &["echinacea"],
    ),
    (
        "peony",
        "Peony",
        C::Perennial,
        900.,
        900.,
        S::Round,
        &["paeonia"],
    ),
    (
        "allium",
        "Allium",
        C::Perennial,
        300.,
        1000.,
        S::Star,
        &["ornamental onion"],
    ),
    (
        "agapanthus",
        "Agapanthus",
        C::Perennial,
        600.,
        900.,
        S::Spiky,
        &["african lily"],
    ),
    (
        "sedum",
        "Sedum",
        C::Perennial,
        500.,
        500.,
        S::Round,
        &["stonecrop", "hylotelephium"],
    ),
    (
        "catmint",
        "Catmint",
        C::Perennial,
        600.,
        500.,
        S::Spiky,
        &["nepeta"],
    ),
    (
        "astrantia",
        "Astrantia",
        C::Perennial,
        500.,
        700.,
        S::Star,
        &["masterwort"],
    ),
    (
        "verbena",
        "Verbena",
        C::Perennial,
        500.,
        1500.,
        S::Star,
        &["verbena bonariensis", "purpletop"],
    ),
    (
        "rudbeckia",
        "Black-eyed Susan",
        C::Perennial,
        600.,
        900.,
        S::Star,
        &["rudbeckia"],
    ),
    (
        "penstemon",
        "Penstemon",
        C::Perennial,
        500.,
        800.,
        S::Spiky,
        &["beardtongue"],
    ),
    (
        "alchemilla",
        "Lady's Mantle",
        C::Perennial,
        600.,
        400.,
        S::Leafy,
        &["alchemilla"],
    ),
    (
        "heuchera",
        "Heuchera",
        C::Perennial,
        400.,
        400.,
        S::Leafy,
        &["coral bells"],
    ),
    (
        "cosmos",
        "Cosmos",
        C::Annual,
        600.,
        1200.,
        S::Star,
        &["annual", "bedding"],
    ),
    // grasses
    (
        "grass",
        "Ornamental Grass",
        C::Grass,
        800.,
        1200.,
        S::Spiky,
        &[],
    ),
    (
        "miscanthus",
        "Miscanthus",
        C::Grass,
        1500.,
        2000.,
        S::Spiky,
        &["silver grass", "maiden grass"],
    ),
    (
        "stipa",
        "Mexican Feather Grass",
        C::Grass,
        600.,
        800.,
        S::Spiky,
        &["stipa", "nassella"],
    ),
    (
        "pennisetum",
        "Fountain Grass",
        C::Grass,
        900.,
        900.,
        S::Spiky,
        &["pennisetum"],
    ),
    ("carex", "Sedge", C::Grass, 500., 400., S::Spiky, &["carex"]),
    (
        "fescue",
        "Blue Fescue",
        C::Grass,
        300.,
        300.,
        S::Spiky,
        &["festuca"],
    ),
    // climbers
    (
        "clematis",
        "Clematis",
        C::Climber,
        1000.,
        3000.,
        S::Star,
        &[],
    ),
    (
        "wisteria",
        "Wisteria",
        C::Climber,
        6000.,
        9000.,
        S::Leafy,
        &[],
    ),
    (
        "honeysuckle",
        "Honeysuckle",
        C::Climber,
        2000.,
        5000.,
        S::Star,
        &["lonicera"],
    ),
    (
        "climbing_rose",
        "Climbing Rose",
        C::Climber,
        3000.,
        4000.,
        S::Round,
        &["rambling rose", "rambler"],
    ),
    (
        "ivy",
        "Ivy",
        C::Climber,
        3000.,
        6000.,
        S::Leafy,
        &["hedera"],
    ),
    (
        "jasmine",
        "Star Jasmine",
        C::Climber,
        2500.,
        5000.,
        S::Star,
        &["trachelospermum", "jasmine"],
    ),
    // edibles
    ("tomato", "Tomato", C::Vegetable, 600., 1500., S::Leafy, &[]),
    (
        "lettuce",
        "Lettuce",
        C::Vegetable,
        300.,
        250.,
        S::Leafy,
        &["salad"],
    ),
    (
        "strawberry",
        "Strawberry",
        C::Vegetable,
        400.,
        200.,
        S::Leafy,
        &["fruit"],
    ),
    (
        "courgette",
        "Courgette",
        C::Vegetable,
        1200.,
        600.,
        S::Leafy,
        &["zucchini", "squash"],
    ),
    (
        "runner_bean",
        "Runner Beans",
        C::Vegetable,
        600.,
        2500.,
        S::Leafy,
        &["beans", "climbing beans"],
    ),
    (
        "kale",
        "Kale",
        C::Vegetable,
        600.,
        700.,
        S::Leafy,
        &["cabbage", "brassica"],
    ),
    ("potato", "Potato", C::Vegetable, 600., 600., S::Leafy, &[]),
    ("basil", "Basil", C::Herb, 300., 400., S::Leafy, &[]),
    ("mint", "Mint", C::Herb, 900., 600., S::Leafy, &["mentha"]),
    ("thyme", "Thyme", C::Herb, 400., 250., S::Spiky, &["thymus"]),
    ("chives", "Chives", C::Herb, 300., 400., S::Spiky, &[]),
    ("parsley", "Parsley", C::Herb, 400., 400., S::Leafy, &[]),
    (
        "sage_herb",
        "Common Sage",
        C::Herb,
        600.,
        600.,
        S::Leafy,
        &["sage", "salvia officinalis"],
    ),
    (
        "pear",
        "Pear Tree",
        C::FruitTree,
        3500.,
        5000.,
        S::Round,
        &["pyrus", "fruit tree", "european pear"],
    ),
    (
        "asian_pear",
        "Asian Pear",
        C::FruitTree,
        3500.,
        4500.,
        S::Round,
        &["pyrus pyrifolia", "nashi", "fruit tree"],
    ),
    (
        "quince",
        "Quince",
        C::FruitTree,
        3500.,
        4000.,
        S::Round,
        &["cydonia", "fruit tree"],
    ),
    (
        "sweet_cherry",
        "Sweet Cherry",
        C::FruitTree,
        5000.,
        6000.,
        S::Round,
        &["prunus avium", "cherry", "fruit tree"],
    ),
    (
        "sour_cherry",
        "Sour Cherry",
        C::FruitTree,
        3500.,
        4000.,
        S::Round,
        &["prunus cerasus", "morello", "cherry", "fruit tree"],
    ),
    (
        "plum",
        "Plum Tree",
        C::FruitTree,
        4000.,
        4500.,
        S::Round,
        &["prunus domestica", "damson", "greengage", "fruit tree"],
    ),
    (
        "cherry_plum",
        "Cherry Plum",
        C::FruitTree,
        4000.,
        5000.,
        S::Round,
        &["prunus cerasifera", "alycha", "myrobalan", "fruit tree"],
    ),
    (
        "apricot",
        "Apricot",
        C::FruitTree,
        4500.,
        5000.,
        S::Round,
        &["prunus armeniaca", "fruit tree"],
    ),
    (
        "peach",
        "Peach Tree",
        C::FruitTree,
        4000.,
        4000.,
        S::Round,
        &["prunus persica", "fruit tree"],
    ),
    (
        "nectarine",
        "Nectarine",
        C::FruitTree,
        4000.,
        4000.,
        S::Round,
        &["prunus persica nucipersica", "fruit tree"],
    ),
    (
        "fig",
        "Fig Tree",
        C::FruitTree,
        4000.,
        3500.,
        S::Leafy,
        &["ficus carica", "fruit tree"],
    ),
    (
        "pomegranate",
        "Pomegranate",
        C::FruitTree,
        3000.,
        3500.,
        S::Leafy,
        &["punica granatum", "fruit tree"],
    ),
    (
        "persimmon",
        "Persimmon",
        C::FruitTree,
        4500.,
        6000.,
        S::Round,
        &["diospyros kaki", "kaki", "sharon fruit", "fruit tree"],
    ),
    (
        "mulberry",
        "Mulberry",
        C::FruitTree,
        6000.,
        7000.,
        S::Round,
        &["morus", "white mulberry", "black mulberry", "fruit tree"],
    ),
    (
        "medlar",
        "Medlar",
        C::FruitTree,
        4000.,
        4000.,
        S::Round,
        &["mespilus germanica", "fruit tree"],
    ),
    (
        "loquat",
        "Loquat",
        C::FruitTree,
        4000.,
        5000.,
        S::Leafy,
        &["eriobotrya japonica", "japanese medlar", "fruit tree"],
    ),
    (
        "lemon",
        "Lemon Tree",
        C::FruitTree,
        3000.,
        3500.,
        S::Round,
        &["citrus limon", "citrus", "fruit tree"],
    ),
    (
        "orange",
        "Orange Tree",
        C::FruitTree,
        3500.,
        4500.,
        S::Round,
        &["citrus sinensis", "citrus", "fruit tree"],
    ),
    (
        "mandarin",
        "Mandarin",
        C::FruitTree,
        3000.,
        3500.,
        S::Round,
        &[
            "citrus reticulata",
            "tangerine",
            "clementine",
            "citrus",
            "fruit tree",
        ],
    ),
    (
        "feijoa",
        "Feijoa",
        C::FruitTree,
        3000.,
        3500.,
        S::Leafy,
        &["acca sellowiana", "pineapple guava", "fruit tree"],
    ),
    (
        "jujube",
        "Jujube",
        C::FruitTree,
        4000.,
        6000.,
        S::Leafy,
        &["ziziphus jujuba", "chinese date", "fruit tree"],
    ),
    (
        "walnut",
        "Walnut Tree",
        C::FruitTree,
        10000.,
        15000.,
        S::Round,
        &["juglans regia", "nut tree"],
    ),
    (
        "hazelnut",
        "Hazelnut",
        C::FruitTree,
        4000.,
        5000.,
        S::Leafy,
        &["corylus avellana", "filbert", "cobnut", "nut tree"],
    ),
    (
        "almond",
        "Almond Tree",
        C::FruitTree,
        5000.,
        6000.,
        S::Round,
        &["prunus dulcis", "nut tree"],
    ),
    (
        "chestnut",
        "Sweet Chestnut",
        C::FruitTree,
        10000.,
        15000.,
        S::Round,
        &["castanea sativa", "nut tree"],
    ),
    (
        "pistachio",
        "Pistachio",
        C::FruitTree,
        5000.,
        6000.,
        S::Leafy,
        &["pistacia vera", "nut tree"],
    ),
];

fn features() -> Vec<(
    FeatureId,
    &'static str,
    &'static str,
    &'static [&'static str],
)> {
    use FeatureId::*;
    vec![
        (
            Bed,
            "bed",
            EN.feat_bed,
            &["border", "flower bed", "planting"],
        ),
        (Lawn, "lawn", EN.feat_lawn, &["grass", "turf"]),
        (
            Paving,
            "paving",
            EN.feat_paving,
            &["patio", "terrace", "slabs"],
        ),
        (Gravel, "gravel", EN.feat_gravel, &["shingle", "stones"]),
        (Water, "water", EN.feat_water, &["pond", "pool"]),
        (Path, "path", EN.feat_path, &["walkway", "stepping stones"]),
        (Fence, "fence", EN.feat_fence, &["panel", "boundary"]),
        (Wall, "wall", EN.feat_wall, &["brick", "retaining wall"]),
        (Hedge, "hedge", EN.feat_hedge, &["hedging"]),
        (Shed, "shed", EN.feat_shed, &["storage", "summerhouse"]),
        (
            Greenhouse,
            "greenhouse",
            EN.feat_greenhouse,
            &["glasshouse", "polytunnel"],
        ),
        (
            Pergola,
            "pergola",
            EN.feat_pergola,
            &["arbour", "arbor", "arch"],
        ),
        (
            RaisedBed,
            "raised_bed",
            EN.feat_raised_bed,
            &["planter", "veg bed"],
        ),
        (
            Seating,
            "seating",
            EN.feat_seating,
            &["bench", "chairs", "table", "furniture"],
        ),
    ]
}

/// Everything the catalog offers: plants grouped Trees…Edibles, then features.
pub fn catalog() -> Vec<CatalogEntry> {
    let mut entries: Vec<CatalogEntry> = PLANTS
        .iter()
        .map(
            |&(id, name, category, spread, height, symbol, aliases)| CatalogEntry {
                id: id.into(),
                name: name.into(),
                aliases: aliases.iter().map(|a| a.to_string()).collect(),
                group: group_of(category),
                kind: EntryKind::Plant(PlantDef {
                    id: id.into(),
                    name: name.into(),
                    category,
                    spread,
                    height,
                    symbol,
                    custom: false,
                    aliases: Vec::new(),
                }),
            },
        )
        .collect();
    entries.sort_by_key(|e| e.group); // stable: keeps the order within a group
    entries.extend(
        features()
            .into_iter()
            .map(|(f, id, name, aliases)| CatalogEntry {
                id: format!("feature-{id}"),
                name: name.into(),
                aliases: aliases.iter().map(|a| a.to_string()).collect(),
                group: Group::Features,
                kind: EntryKind::Feature(f),
            }),
    );
    entries.extend(HouseTool::ALL.into_iter().map(|t| CatalogEntry {
        id: format!("house-{t:?}").to_lowercase(),
        name: t.label().into(),
        aliases: Vec::new(),
        group: Group::House,
        kind: EntryKind::House(t),
    }));
    entries.extend(furniture().into_iter().map(|f| CatalogEntry {
        id: format!("furniture-{}", f.id),
        name: f.name.into(),
        aliases: f.aliases.iter().map(|a| a.to_string()).collect(),
        group: f.group,
        kind: EntryKind::Furniture(f),
    }));
    entries
}

/// The built-in catalog plus the person's own plants, each placed at the end
/// of its group (in the order given).
pub fn catalog_with(custom: &[PlantDef]) -> Vec<CatalogEntry> {
    let mut entries = catalog();
    for p in custom {
        let group = group_of(p.category);
        let at = entries.iter().rposition(|e| e.group == group).map_or_else(
            || {
                entries
                    .iter()
                    .position(|e| e.group > group)
                    .unwrap_or(entries.len())
            },
            |i| i + 1,
        );
        entries.insert(
            at,
            CatalogEntry {
                id: p.id.clone(),
                name: p.name.clone(),
                aliases: p.aliases.clone(),
                group,
                kind: EntryKind::Plant(p.clone()),
            },
        );
    }
    entries
}

/// Flower colours on the plan. `None`: grown for its leaves.
const FLOWERS: &[(&str, Option<Color>)] = &[
    ("salvia", Some(Color(124, 107, 176, 255))),
    ("geranium", Some(Color(156, 127, 192, 255))),
    ("foxglove", Some(Color(197, 135, 174, 255))),
    ("echinacea", Some(Color(204, 127, 158, 255))),
    ("peony", Some(Color(221, 160, 180, 255))),
    ("allium", Some(Color(154, 120, 184, 255))),
    ("agapanthus", Some(Color(127, 149, 204, 255))),
    ("sedum", Some(Color(201, 135, 146, 255))),
    ("catmint", Some(Color(147, 144, 198, 255))),
    ("astrantia", Some(Color(217, 180, 191, 255))),
    ("verbena", Some(Color(166, 120, 180, 255))),
    ("rudbeckia", Some(Color(221, 174, 69, 255))),
    ("penstemon", Some(Color(201, 122, 144, 255))),
    ("cosmos", Some(Color(222, 157, 187, 255))),
    ("clematis", Some(Color(142, 119, 184, 255))),
    ("wisteria", Some(Color(169, 155, 208, 255))),
    ("honeysuckle", Some(Color(227, 184, 122, 255))),
    ("climbing_rose", Some(Color(217, 142, 156, 255))),
    ("jasmine", Some(Color(244, 241, 228, 255))),
    ("lavender", Some(Color(148, 134, 196, 255))),
    ("rose", Some(Color(213, 130, 147, 255))),
    ("hosta", None),
    ("fern", None),
    ("alchemilla", None),
    ("heuchera", None),
    ("ivy", None),
];

/// The colour of a plant's flowers (or fruit) on the plan, if it shows any.
/// Looked up, never saved: plants the catalog doesn't know get a quiet one.
pub fn flower_colour(catalog_id: Option<&str>, category: C) -> Option<Color> {
    if let Some((_, colour)) = catalog_id.and_then(|id| FLOWERS.iter().find(|(f, _)| *f == id)) {
        return *colour;
    }
    match category {
        C::Perennial | C::Annual | C::Climber => Some(Color(203, 179, 196, 255)),
        C::FruitTree => Some(Color(201, 105, 90, 255)),
        _ => None,
    }
}

/// Every built-in plant, in catalog order.
pub fn builtin_plants() -> Vec<PlantDef> {
    catalog()
        .into_iter()
        .filter_map(|e| match e.kind {
            EntryKind::Plant(p) => Some(p),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{DrawTarget, LineTarget, ToolKind};
    use loma_core::model::{AreaType, LinearKind, StructureKind};

    const OLD_IDS: [&str; 20] = [
        "oak",
        "birch",
        "apple",
        "cherry",
        "acer",
        "yew",
        "box",
        "lavender",
        "rose",
        "hydrangea",
        "rosemary",
        "hosta",
        "salvia",
        "geranium",
        "grass",
        "fern",
        "clematis",
        "tomato",
        "lettuce",
        "basil",
    ];

    #[test]
    fn flowers_come_from_the_catalog() {
        let quiet = Some(Color(203, 179, 196, 255));
        assert_eq!(
            flower_colour(Some("lavender"), C::Shrub),
            Some(Color(148, 134, 196, 255))
        );
        assert_eq!(flower_colour(Some("fern"), C::Perennial), None);
        assert_eq!(flower_colour(None, C::Perennial), quiet);
        assert_eq!(flower_colour(Some("my-own"), C::Perennial), quiet);
        assert_eq!(flower_colour(Some("oak"), C::Tree), None);
        assert_eq!(
            flower_colour(Some("apple"), C::FruitTree),
            Some(Color(201, 105, 90, 255))
        );
    }

    #[test]
    fn every_flower_id_is_in_the_catalog() {
        let ids: Vec<String> = builtin_plants().into_iter().map(|p| p.id).collect();
        for (id, _) in FLOWERS {
            assert!(ids.iter().any(|i| i == id), "{id} is not a plant");
        }
    }

    #[test]
    fn fruit_trees_group_is_full() {
        let c = catalog();
        let fruit: Vec<_> = c.iter().filter(|e| e.group == Group::FruitTrees).collect();
        assert!(fruit.len() >= 20, "{}", fruit.len());
        for e in &fruit {
            let EntryKind::Plant(p) = &e.kind else {
                panic!("{} is not a plant", e.id)
            };
            assert!(
                p.is_finite() && p.spread > 0.0 && p.height > 0.0,
                "{}",
                e.id
            );
            assert_eq!(p.category, C::FruitTree, "{}", e.id);
            assert!(!e.aliases.is_empty(), "{} has no other names", e.id);
        }
        let mut ids: Vec<_> = c.iter().map(|e| e.id.as_str()).collect();
        ids.sort_unstable();
        let before = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), before, "duplicate ids");
    }

    #[test]
    fn search_finds_fruit_by_any_name() {
        let c = catalog();
        for q in ["pomegranate", "malus", "fig", "walnut", "persimmon"] {
            let hits = crate::search::search(&c, q, None);
            let first = hits.first().map(|&i| &c[i]);
            assert_eq!(
                first.map(|e| e.group),
                Some(Group::FruitTrees),
                "{q}: {:?}",
                first.map(|e| &e.name)
            );
        }
    }

    #[test]
    fn ids_are_unique_and_old_ids_unchanged() {
        let c = catalog();
        let mut ids: Vec<_> = c.iter().map(|e| e.id.clone()).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), c.len());
        let lav = builtin_plants()
            .into_iter()
            .find(|p| p.id == "lavender")
            .unwrap();
        assert_eq!(
            (lav.name.as_str(), lav.spread, lav.height),
            ("Lavender", 600., 500.)
        );
        for id in OLD_IDS {
            assert!(builtin_plants().iter().any(|p| p.id == id), "{id} missing");
        }
    }

    #[test]
    fn the_catalog_is_big_and_sane() {
        let plants = builtin_plants();
        assert!(plants.len() >= 55, "{}", plants.len());
        for p in &plants {
            assert!(
                p.spread >= 100. && p.spread <= 20_000. && p.height >= 50. && p.height <= 30_000.,
                "{}",
                p.id
            );
            assert!(!p.custom && !p.name.is_empty());
        }
        for g in [
            Group::Trees,
            Group::Shrubs,
            Group::Perennials,
            Group::Grasses,
            Group::Climbers,
            Group::Edibles,
        ] {
            assert!(
                catalog().iter().filter(|e| e.group == g).count() >= 4,
                "{g:?}"
            );
        }
        assert_eq!(
            catalog()
                .iter()
                .filter(|e| e.group == Group::Features)
                .count(),
            14
        );
        // plants come before features, grouped
        let groups: Vec<Group> = catalog().iter().map(|e| e.group).collect();
        let mut sorted = groups.clone();
        sorted.sort_by_key(|g| *g as u8);
        assert_eq!(groups, sorted);
    }

    #[test]
    fn features_pick_the_right_tool() {
        assert!(matches!(
            feature_tool(FeatureId::Greenhouse),
            ToolKind::Rect(DrawTarget::Structure(StructureKind::Greenhouse))
        ));
        assert!(matches!(
            feature_tool(FeatureId::Water),
            ToolKind::Ellipse(DrawTarget::Area(AreaType::Water))
        ));
        assert!(matches!(
            feature_tool(FeatureId::Hedge),
            ToolKind::Polyline(LineTarget::Linear {
                kind: LinearKind::Hedge,
                ..
            })
        ));
        assert_eq!(structure_height(StructureKind::RaisedBed), 400.);
        assert_eq!(structure_height(StructureKind::Shed), 2200.);
    }
}
