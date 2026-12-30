//! Files where two objects share one id (damaged or edited by hand) open with
//! an id for each, so everything can be selected, deleted and brought back.

use std::collections::HashSet;

use loma_core::command::Command;
use loma_core::editor::Editor;
use loma_core::io;
use loma_core::model::{Document, ObjectId, ObjectKind};
use serde_json::Value;

fn house() -> Value {
    serde_json::from_str(include_str!("fixtures/house_v5.loma.json")).unwrap()
}

fn open(file: &Value) -> Document {
    io::from_json(&file.to_string()).unwrap()
}

fn ids(doc: &Document) -> HashSet<ObjectId> {
    doc.objects.iter().map(|o| o.id).collect()
}

/// The place in the file of the first object of a type.
fn first(file: &Value, kind: &str) -> usize {
    let all = file["objects"].as_array().unwrap();
    all.iter().position(|o| o["kind"]["type"] == kind).unwrap()
}

#[test]
fn a_repeated_object_gets_its_own_id_and_undo_works() {
    let mut file = house();
    let wall = first(&file, "wall");
    let mut twin = file["objects"][wall].clone();
    twin["name"] = "Twin".into();
    let objects = file["objects"].as_array_mut().unwrap();
    objects.extend([twin.clone(), twin]);
    let doc = open(&file);
    assert_eq!(doc.objects.len(), file["objects"].as_array().unwrap().len());
    assert_eq!(ids(&doc).len(), doc.objects.len(), "every id is used once");

    let id = doc.objects[wall].id;
    assert_eq!(
        serde_json::to_value(id).unwrap(),
        file["objects"][wall]["id"],
        "the first keeps its id"
    );
    let before = doc.objects.len();
    let twin = doc.objects.iter().find(|o| o.name == "Twin").unwrap().id;
    let mut e = Editor::new(doc);
    e.execute(Command::Delete { id: twin }, 1).unwrap();
    assert_eq!(e.doc().objects.len(), before - 1);
    assert!(e.undo(2));
    assert_eq!(e.doc().objects.len(), before);
}

/// A wall and something else share an id, the other one first: the wall keeps
/// it, so its doors and windows stay.
#[test]
fn a_wall_keeps_the_id_its_openings_use() {
    let mut file = house();
    let opening = first(&file, "opening");
    let wall_id = file["objects"][opening]["kind"]["on"]["wall"].clone();
    let count = |doc: &Document| {
        let opening = |o: &&loma_core::model::Object| matches!(o.kind, ObjectKind::Opening { .. });
        doc.objects.iter().filter(opening).count()
    };
    let before = count(&open(&file));
    let other = {
        let all = file["objects"].as_array().unwrap();
        let i = all
            .iter()
            .position(|o| !["wall", "opening"].contains(&o["kind"]["type"].as_str().unwrap()))
            .unwrap();
        let mut o = all[i].clone();
        o["id"] = wall_id.clone();
        o
    };
    file["objects"].as_array_mut().unwrap().insert(0, other);
    let doc = open(&file);
    assert_eq!(count(&doc), before);
    assert_eq!(ids(&doc).len(), doc.objects.len());
    let wall: ObjectId = serde_json::from_value(wall_id).unwrap();
    assert!(matches!(
        doc.object(wall).unwrap().kind,
        ObjectKind::Wall { .. }
    ));
}

#[test]
fn a_sound_file_keeps_every_id() {
    let file = house();
    let doc = open(&file);
    let in_file: Vec<ObjectId> = file["objects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| serde_json::from_value(o["id"].clone()).unwrap())
        .collect();
    assert_eq!(
        doc.objects.iter().map(|o| o.id).collect::<Vec<_>>(),
        in_file
    );
}
