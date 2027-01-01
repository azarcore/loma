//! Floors above the ground: in the design, in its file, and one at a time.

use std::borrow::Cow;

use loma_core::command::{Command, CommandError};
use loma_core::geometry::Point;
use loma_core::io::{from_json, to_json};
use loma_core::model::{
    Covering, DEFAULT_CEILING, Document, DoorStyle, Object, ObjectId, ObjectKind, OpeningKind,
    PlantCategory, PlantSymbol, RoofStyle, Storey, StoreyId, WallAnchor,
};
use loma_core::query::{floor_below, floor_view, house_outlines, outer_walls, up_to};

const V4: &str = include_str!("fixtures/house_v4.loma.json");
const V5: &str = include_str!("fixtures/house_v5.loma.json");

fn storey(ceiling: f64) -> Storey {
    Storey {
        id: StoreyId::new(),
        name: String::new(),
        ceiling,
    }
}

fn with_floors(ground: f64, above: &[f64]) -> Document {
    let mut d = Document::new("House", 0);
    let storeys = above.iter().map(|c| storey(*c)).collect();
    d.apply(
        Command::SetStoreys {
            ground_ceiling: Some(ground),
            storeys,
        },
        0,
    )
    .unwrap();
    d
}

fn add(d: &mut Document, floor: Option<StoreyId>, kind: ObjectKind) -> ObjectId {
    let mut object = Object::new("x", kind, d.layers[0].id);
    object.storey = floor;
    let (id, index) = (object.id, d.objects.len());
    d.apply(Command::Insert { object, index }, 0).unwrap();
    id
}

fn wall(a: (f64, f64), b: (f64, f64)) -> ObjectKind {
    ObjectKind::Wall {
        start: Point::new(a.0, a.1),
        end: Point::new(b.0, b.1),
        thickness: 300.,
        height: 2500.,
    }
}

fn door(wall: ObjectId) -> ObjectKind {
    ObjectKind::Opening {
        on: WallAnchor { wall, at: 1000. },
        width: 800.,
        kind: OpeningKind::Door {
            style: DoorStyle::Single,
            height: 2100.,
            flip_hinge: false,
            flip_side: false,
        },
    }
}

#[test]
fn levels_stack() {
    let d = with_floors(2500., &[2400., 2600.]);
    let [a, b] = [d.storeys[0].id, d.storeys[1].id];
    assert_eq!(d.level(None), 0.);
    assert_eq!(d.level(Some(a)), 2800.);
    assert_eq!(d.level(Some(b)), 5500.);
    assert_eq!(d.ceiling(None), 2500.);
    assert_eq!(d.ceiling(Some(b)), 2600.);
    assert_eq!(Document::new("x", 0).ceiling(None), DEFAULT_CEILING);
}

#[test]
fn a_house_without_upper_floors_saves_as_before() {
    let text = to_json(&from_json(V4).unwrap()).unwrap();
    let v: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(v["schema_version"], 4);
    assert!(!text.contains("storey") && !text.contains("ground_ceiling"));
}

#[test]
fn an_upper_floor_saves_as_version_5_and_comes_back() {
    let mut d = with_floors(2500., &[2400.]);
    let up = Some(d.storeys[0].id);
    let w = add(&mut d, up, wall((0., 0.), (4000., 0.)));
    add(&mut d, up, door(w));
    let text = to_json(&d).unwrap();
    let v: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(v["schema_version"], 5);
    assert_eq!(from_json(&text).unwrap(), d);

    let d = from_json(V5).unwrap();
    assert_eq!(d.storeys.len(), 1);
    let doors = |floor| {
        d.objects
            .iter()
            .filter(|o| o.storey == floor && matches!(o.kind, ObjectKind::Opening { .. }))
            .count()
    };
    assert_eq!((doors(None), doors(Some(d.storeys[0].id))), (1, 1));
}

#[test]
fn set_storeys_undoes() {
    let mut d = with_floors(2500., &[2400.]);
    let was = d.clone();
    let back = d
        .apply(
            Command::SetStoreys {
                ground_ceiling: None,
                storeys: vec![],
            },
            0,
        )
        .unwrap();
    assert!(d.storeys.is_empty() && d.ground_ceiling.is_none());
    d.apply(back, 0).unwrap();
    assert_eq!(d, was);
}

#[test]
fn a_floor_in_use_cannot_go() {
    let mut d = with_floors(2500., &[2400.]);
    let up = Some(d.storeys[0].id);
    add(&mut d, up, wall((0., 0.), (4000., 0.)));
    let was = d.clone();
    let none = Command::SetStoreys {
        ground_ceiling: None,
        storeys: vec![],
    };
    assert_eq!(d.apply(none, 1), Err(CommandError::StoreyInUse));
    let mut object = Object::new("x", wall((0., 0.), (1., 0.)), d.layers[0].id);
    object.storey = Some(StoreyId::new());
    let insert = Command::Insert { object, index: 0 };
    assert_eq!(d.apply(insert, 1), Err(CommandError::UnknownStorey));
    let mut moved = d.objects[0].clone();
    moved.storey = Some(StoreyId::new());
    assert_eq!(
        d.apply(Command::Replace { object: moved }, 1),
        Err(CommandError::UnknownStorey)
    );
    let bad = Command::SetStoreys {
        ground_ceiling: Some(f64::NAN),
        storeys: d.storeys.clone(),
    };
    assert_eq!(d.apply(bad, 1), Err(CommandError::InvalidValue));
    assert_eq!(d, was);
}

#[test]
fn a_broken_file_is_repaired() {
    let mut d = with_floors(2500., &[2400.]);
    let up = Some(d.storeys[0].id);
    let w = add(&mut d, up, wall((0., 0.), (4000., 0.)));
    let dr = add(&mut d, up, door(w));
    let lost = add(&mut d, up, wall((0., 0.), (0., 4000.)));
    d.objects[1].storey = None;
    d.objects[2].storey = Some(StoreyId::new());
    d.ground_ceiling = Some(f64::INFINITY);
    d.storeys[0].ceiling = 100.;
    let twice = d.storeys[0].clone();
    d.storeys.push(twice);
    assert!(d.repair());
    assert_eq!(d.object(dr).unwrap().storey, up);
    assert_eq!(d.object(lost).unwrap().storey, None);
    assert_eq!(d.ground_ceiling, Some(DEFAULT_CEILING));
    assert_eq!(d.storeys.len(), 1);
    assert_eq!(d.storeys[0].ceiling, 1800.);
    assert!(!d.repair());
}

/// A closed `w` × `h` house (300 mm walls) on `floor`.
fn house(d: &mut Document, floor: Option<StoreyId>, w: f64, h: f64) -> Vec<ObjectId> {
    [
        ((0., 0.), (w, 0.)),
        ((w, 0.), (w, h)),
        ((w, h), (0., h)),
        ((0., h), (0., 0.)),
    ]
    .map(|(a, b)| add(d, floor, wall(a, b)))
    .to_vec()
}

fn plant() -> ObjectKind {
    ObjectKind::Plant {
        position: Point::new(9000., 0.),
        spread: 500.,
        height: 500.,
        symbol: PlantSymbol::Round,
        category: PlantCategory::Shrub,
        catalog_id: None,
    }
}

fn label(text: &str) -> ObjectKind {
    ObjectKind::Label {
        position: Point::ZERO,
        text: text.into(),
        size: 300.,
    }
}

fn ids(d: &Document) -> Vec<ObjectId> {
    d.objects.iter().map(|o| o.id).collect()
}

#[test]
fn stacked_walls_do_not_join() {
    let mut d = with_floors(2500., &[2500.]);
    let up = Some(d.storeys[0].id);
    let ground = house(&mut d, None, 5000., 4000.);
    let alone = house_outlines(&d);
    let across = add(&mut d, up, wall((-1000., -1000.), (1000., 1000.)));
    let corner = add(&mut d, up, wall((5000., 0.), (8000., 0.)));
    let both = house_outlines(&d);
    for id in ground {
        assert_eq!(alone[&id], both[&id]);
    }
    assert!(both.contains_key(&across) && both.contains_key(&corner));
}

#[test]
fn a_view_has_the_garden_and_one_floor() {
    let mut d = Document::new("House", 0);
    house(&mut d, None, 5000., 4000.);
    assert!(matches!(floor_view(&d, None), Cow::Borrowed(_)));
    // a floor that isn't there has nothing on it
    assert!(floor_view(&d, Some(StoreyId::new())).objects.is_empty());

    let mut d = with_floors(2500., &[2500., 2500.]);
    let [a, b] = [Some(d.storeys[0].id), Some(d.storeys[1].id)];
    let below = add(&mut d, None, wall((0., 0.), (4000., 0.)));
    let shrub = add(&mut d, None, plant());
    let patio = add(&mut d, None, label("Patio"));
    let upper = add(&mut d, a, wall((0., 0.), (4000., 0.)));
    let note = add(&mut d, a, label("Bath here"));
    let top = add(&mut d, b, wall((0., 0.), (4000., 0.)));
    assert_eq!(ids(&floor_view(&d, None)), [below, shrub, patio]);
    assert_eq!(ids(&floor_view(&d, a)), [shrub, upper, note]);
    assert_eq!(ids(&floor_view(&d, b)), [shrub, top]);
    assert_eq!(floor_view(&d, a).ceiling(a), 2500.);
    assert_eq!(floor_below(&d, d.storeys[1].id), a);
    assert_eq!(floor_below(&d, d.storeys[0].id), None);
}

#[test]
fn up_to_leaves_the_lower_floors() {
    let mut d = with_floors(2500., &[2400., 2600.]);
    let [a, b] = [Some(d.storeys[0].id), Some(d.storeys[1].id)];
    let shrub = add(&mut d, None, plant());
    let below = add(&mut d, None, wall((0., 0.), (4000., 0.)));
    let upper = add(&mut d, a, wall((0., 0.), (4000., 0.)));
    let top = add(&mut d, b, wall((0., 0.), (4000., 0.)));
    let cut = up_to(&d, a);
    assert_eq!(cut.storeys.len(), 1);
    assert_eq!(cut.level(a), d.level(a));
    assert_eq!(ids(&cut), [shrub, below, upper]);
    assert_eq!(ids(&up_to(&d, None)), [shrub, below]);
    assert_eq!(ids(&up_to(&d, b)), [shrub, below, upper, top]);
    // what is left still saves and opens
    assert_eq!(from_json(&to_json(&cut).unwrap()).unwrap(), cut);
}

#[test]
fn up_to_takes_off_the_roof_over_it() {
    let mut d = with_floors(2500., &[2400.]);
    let a = Some(d.storeys[0].id);
    let roof = || ObjectKind::Roof {
        center: Point::ZERO,
        length: 8000.,
        width: 6000.,
        rotation: 0.,
        style: RoofStyle::Gable,
        pitch: 35.,
        overhang: 300.,
        covering: Covering::Tiles,
    };
    let lean_to = add(&mut d, None, roof());
    let _main = add(&mut d, a, roof());
    assert_eq!(ids(&up_to(&d, a)), [lean_to]);
    assert_eq!(ids(&up_to(&d, None)), []);
}

#[test]
fn outer_walls_are_those_with_air_beside_them() {
    let mut d = Document::new("House", 0);
    let four = house(&mut d, None, 5000., 4000.);
    add(&mut d, None, wall((2500., 0.), (2500., 4000.)));
    // stands in the garden, closes nothing off
    add(&mut d, None, wall((9000., 0.), (9000., 4000.)));
    assert_eq!(outer_walls(&d, None), four);

    // an L, whose long inner wall is outside for part of its length only
    let mut d = Document::new("House", 0);
    let mut l = house(&mut d, None, 5000., 4000.);
    l.push(add(&mut d, None, wall((5000., 2000.), (8000., 2000.))));
    l.push(add(&mut d, None, wall((8000., 2000.), (8000., 4000.))));
    l.push(add(&mut d, None, wall((8000., 4000.), (5000., 4000.))));
    assert_eq!(outer_walls(&d, None), l);

    let mut d = Document::new("House", 0);
    add(&mut d, None, wall((0., 0.), (4000., 0.)));
    assert!(outer_walls(&d, None).is_empty());
}
