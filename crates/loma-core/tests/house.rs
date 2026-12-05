//! House objects in the document: walls, openings, rooms, furniture.

use loma_core::command::Command;
use loma_core::geometry::{Point, Shape};
use loma_core::io::{from_json, to_json};
use loma_core::model::{
    Document, DoorStyle, FloorFinish, Object, ObjectId, ObjectKind, OpeningKind,
};
use loma_core::query::hit_test;

fn wall() -> ObjectKind {
    ObjectKind::Wall {
        shape: Shape::polyline(&[Point::new(0., 0.), Point::new(4000., 0.)], false),
        thickness: 300.,
        height: 2500.,
    }
}

fn door(wall: ObjectId) -> ObjectKind {
    ObjectKind::Opening {
        wall,
        segment: 0,
        at: 1000.,
        width: 800.,
        kind: OpeningKind::Door {
            style: DoorStyle::Single,
            height: 2100.,
            flip_hinge: false,
            flip_side: false,
        },
    }
}

fn room(seed: Option<Point>) -> ObjectKind {
    ObjectKind::Room {
        shape: Shape::rect(Point::ZERO, 3000., 2000.),
        floor: FloorFinish::Wood,
        height: 2500.,
        seed,
    }
}

fn sofa(rotation: f64) -> ObjectKind {
    ObjectKind::Furniture {
        catalog_id: "sofa-3".into(),
        center: Point::ZERO,
        width: 2000.,
        depth: 1000.,
        height: 800.,
        rotation,
    }
}

fn insert(d: &mut Document, kind: ObjectKind) -> ObjectId {
    let o = Object::new("x", kind, d.layers[0].id);
    let id = o.id;
    let index = d.objects.len();
    d.apply(Command::Insert { object: o, index }, 0).unwrap();
    id
}

#[test]
fn house_kinds_round_trip_json() {
    let mut d = Document::new("g", 0);
    let w = insert(&mut d, wall());
    insert(&mut d, door(w));
    insert(&mut d, room(None));
    insert(&mut d, room(Some(Point::new(5., 5.))));
    insert(&mut d, sofa(30.));
    let v: serde_json::Value = serde_json::from_str(&to_json(&d).unwrap()).unwrap();
    let types: Vec<_> = v["objects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["kind"]["type"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(types, ["wall", "opening", "room", "room", "furniture"]);
    assert!(v["objects"][2]["kind"].get("seed").is_none());
    assert_eq!(v["objects"][3]["kind"]["floor"], "wood");
    assert_eq!(v["objects"][1]["kind"]["kind"]["style"], "single");
    assert_eq!(from_json(&to_json(&d).unwrap()).unwrap(), d);
}

#[test]
fn house_kinds_must_be_finite() {
    let bad = [
        ObjectKind::Wall {
            shape: Shape::polyline(&[Point::ZERO, Point::new(1., 0.)], false),
            thickness: f64::NAN,
            height: 2500.,
        },
        ObjectKind::Opening {
            wall: ObjectId::new(),
            segment: 0,
            at: f64::INFINITY,
            width: 800.,
            kind: OpeningKind::Window {
                sill: 900.,
                head: 2100.,
            },
        },
        ObjectKind::Room {
            shape: Shape::rect(Point::ZERO, 1., 1.),
            floor: FloorFinish::Tile,
            height: 2500.,
            seed: Some(Point::new(f64::NAN, 0.)),
        },
        sofa(f64::NAN),
    ];
    for k in bad {
        assert!(!k.is_finite(), "{k:?}");
    }
    for k in [
        wall(),
        door(ObjectId::new()),
        room(Some(Point::ZERO)),
        sofa(0.),
    ] {
        assert!(k.is_finite(), "{k:?}");
    }
}

fn version(d: &Document) -> u64 {
    let v: serde_json::Value = serde_json::from_str(&to_json(d).unwrap()).unwrap();
    v["schema_version"].as_u64().unwrap()
}

#[test]
fn garden_only_saves_version_1() {
    let mut d = Document::new("g", 0);
    insert(
        &mut d,
        ObjectKind::Area {
            area_type: loma_core::model::AreaType::Lawn,
            shape: Shape::rect(Point::ZERO, 10., 10.),
        },
    );
    assert!(!d.has_house());
    assert_eq!(version(&d), 1);
}

#[test]
fn house_saves_version_2() {
    for kind in [wall(), room(None), sofa(0.), door(ObjectId::new())] {
        let mut d = Document::new("g", 0);
        insert(&mut d, kind);
        assert!(d.has_house());
        assert_eq!(version(&d), 2);
    }
}

#[test]
fn version_1_and_2_load() {
    let mut d = Document::new("g", 0);
    let v1 = to_json(&d).unwrap();
    assert!(from_json(&v1).is_ok());
    insert(&mut d, wall());
    let v2 = to_json(&d).unwrap();
    assert_eq!(from_json(&v2).unwrap(), d);
    let mut v: serde_json::Value = serde_json::from_str(&v2).unwrap();
    v["schema_version"] = 3.into();
    assert!(from_json(&v.to_string()).is_err());
}

#[test]
fn repair_drops_openings_without_their_wall() {
    let mut d = Document::new("g", 0);
    let w = insert(&mut d, wall());
    let lawn = insert(
        &mut d,
        ObjectKind::Area {
            area_type: loma_core::model::AreaType::Lawn,
            shape: Shape::rect(Point::ZERO, 10., 10.),
        },
    );
    let ok = insert(&mut d, door(w));
    insert(&mut d, door(ObjectId::new())); // missing wall
    insert(&mut d, door(lawn)); // not a wall
    let mut far = door(w);
    if let ObjectKind::Opening { segment, .. } = &mut far {
        *segment = 1; // the wall has one segment
    }
    insert(&mut d, far);
    assert!(d.repair());
    let openings: Vec<_> = d
        .objects
        .iter()
        .filter(|o| matches!(o.kind, ObjectKind::Opening { .. }))
        .map(|o| o.id)
        .collect();
    assert_eq!(openings, [ok]);
    assert!(!d.repair());
}

#[test]
fn furniture_hit_uses_rotated_footprint() {
    let mut d = Document::new("g", 0);
    let id = insert(&mut d, sofa(90.));
    assert_eq!(hit_test(&d, Point::new(0., 900.), 1.), Some(id));
    assert_eq!(hit_test(&d, Point::new(900., 0.), 1.), None);
    let mut d = Document::new("g", 0);
    let id = insert(&mut d, sofa(0.));
    assert_eq!(hit_test(&d, Point::new(900., 0.), 1.), Some(id));
}

#[test]
fn walls_and_rooms_hit() {
    let mut d = Document::new("g", 0);
    let r = insert(&mut d, room(None));
    let w = insert(&mut d, wall());
    assert_eq!(hit_test(&d, Point::new(2000., 140.), 1.), Some(w));
    assert_eq!(hit_test(&d, Point::new(2000., 1000.), 1.), Some(r));
}

#[test]
fn openings_hit_on_their_wall_above_it() {
    let mut d = Document::new("g", 0);
    let w = insert(&mut d, wall());
    let o = insert(&mut d, door(w));
    assert_eq!(hit_test(&d, Point::new(1000., 100.), 1.), Some(o));
    assert_eq!(hit_test(&d, Point::new(2000., 100.), 1.), Some(w));
    let span = loma_core::query::opening_span(&d, &d.objects[1].kind).unwrap();
    assert_eq!(
        (span.a, span.b),
        (Point::new(600., 0.), Point::new(1400., 0.))
    );
}
