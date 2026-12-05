//! Sensors placed on the plan.

use loma_core::command::Command;
use loma_core::geometry::{Point, Shape};
use loma_core::io::{from_json, to_json};
use loma_core::model::{Document, Object, ObjectId, ObjectKind};
use loma_core::query::hit_test;

fn sensor(reading: Option<&str>) -> ObjectKind {
    ObjectKind::Sensor {
        device: "demo-bed".into(),
        reading: reading.map(Into::into),
        position: Point::new(1000., 1000.),
    }
}

fn insert(d: &mut Document, kind: ObjectKind) -> ObjectId {
    let o = Object::new("x", kind, d.layers[0].id);
    let id = o.id;
    let index = d.objects.len();
    d.apply(Command::Insert { object: o, index }, 0).unwrap();
    id
}

fn version(d: &Document) -> u64 {
    let v: serde_json::Value = serde_json::from_str(&to_json(d).unwrap()).unwrap();
    v["schema_version"].as_u64().unwrap()
}

#[test]
fn sensor_round_trips_with_version_3() {
    let mut d = Document::new("g", 0);
    insert(&mut d, sensor(None));
    insert(&mut d, sensor(Some("temperature")));
    assert!(d.has_sensors());
    let v: serde_json::Value = serde_json::from_str(&to_json(&d).unwrap()).unwrap();
    assert_eq!(v["objects"][0]["kind"]["type"], "sensor");
    assert!(v["objects"][0]["kind"].get("reading").is_none());
    assert_eq!(v["objects"][1]["kind"]["reading"], "temperature");
    assert_eq!(version(&d), 3);
    assert_eq!(from_json(&to_json(&d).unwrap()).unwrap(), d);
    // a house without sensors still writes 2, a garden 1
    let mut h = Document::new("g", 0);
    insert(
        &mut h,
        ObjectKind::Wall {
            shape: Shape::polyline(&[Point::ZERO, Point::new(1000., 0.)], false),
            thickness: 100.,
            height: 2500.,
        },
    );
    assert_eq!(version(&h), 2);
    assert_eq!(version(&Document::new("g", 0)), 1);
}

#[test]
fn sensor_is_hit_and_finite() {
    let mut d = Document::new("g", 0);
    let id = insert(&mut d, sensor(None));
    assert_eq!(hit_test(&d, Point::new(1200., 1000.), 1.), Some(id));
    assert_eq!(hit_test(&d, Point::new(1400., 1000.), 1.), None);
    let bad = ObjectKind::Sensor {
        device: "x".into(),
        reading: None,
        position: Point::new(f64::NAN, 0.),
    };
    assert!(!bad.is_finite());
}

#[test]
fn version_4_is_refused() {
    let mut v: serde_json::Value =
        serde_json::from_str(&to_json(&Document::new("g", 0)).unwrap()).unwrap();
    v["schema_version"] = 4.into();
    assert!(from_json(&v.to_string()).is_err());
    v["schema_version"] = 3.into();
    assert!(from_json(&v.to_string()).is_ok());
}
