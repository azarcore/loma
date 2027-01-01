//! Numbers no real place has: never let into a design, nor opened from a file.

use loma_core::command::{Command, CommandError};
use loma_core::geometry::Point;
use loma_core::io::{self, LoadError};
use loma_core::model::{Document, Object, ObjectKind};
use serde_json::Value;

/// The lengths of a file: every number but angles, colours, times and counts.
fn lengths(v: &Value, at: String, out: &mut Vec<String>) {
    const NOT: [&str; 16] = [
        "schema_version",
        "revision",
        "modified",
        "created",
        "fill",
        "stroke",
        "sweep",
        "rotation",
        "steps",
        "turn_after",
        "north",
        "opacity",
        "prices",
        "location",
        "width_px",
        "height_px",
    ];
    match v {
        Value::Number(_) => out.push(at),
        Value::Array(a) => {
            for (i, x) in a.iter().enumerate() {
                lengths(x, format!("{at}/{i}"), out);
            }
        }
        Value::Object(o) => {
            for (k, x) in o.iter().filter(|(k, _)| !NOT.contains(&k.as_str())) {
                lengths(x, format!("{at}/{k}"), out);
            }
        }
        _ => {}
    }
}

#[test]
fn no_length_in_a_file_may_be_absurd() {
    let mut tried = 0;
    for file in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures")).unwrap() {
        let path = file.unwrap().path();
        if path.extension().is_none_or(|e| e != "json") {
            continue;
        }
        let whole: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let mut found = Vec::new();
        lengths(&whole, String::new(), &mut found);
        for at in found {
            for (mm, ok) in [(1e12, false), (-1e300, false), (1e9, true)] {
                let mut file = whole.clone();
                *file.pointer_mut(&at).unwrap() = mm.into();
                let got = io::from_json(&file.to_string());
                // ceilings, stairs and roofs are brought into range instead
                let stairs = at
                    .strip_suffix("/width")
                    .or(at.strip_suffix("/going"))
                    .is_some_and(|kind| whole.pointer(kind).unwrap()["type"] == "stairs");
                let roof = at
                    .rsplit_once('/')
                    .is_some_and(|(kind, _)| whole.pointer(kind).unwrap()["type"] == "roof");
                if ok || stairs || roof || at.contains("ceiling") {
                    assert!(got.is_ok(), "{path:?} {at} = {mm}: {got:?}");
                } else {
                    let refused = matches!(got, Err(LoadError::TooBig));
                    assert!(refused, "{path:?} {at} = {mm}");
                }
                tried += 1;
            }
        }
    }
    assert!(tried > 300, "{tried}");
}

#[test]
fn no_edit_makes_an_absurd_length() {
    let mut doc = Document::new("g", 0);
    let layer = doc.layers[0].id;
    let label = |x: f64| ObjectKind::Label {
        position: Point::new(x, 0.0),
        text: "a".into(),
        size: 300.0,
    };
    let object = Object::new("a", label(0.0), layer);
    let id = object.id;
    doc.apply(Command::Insert { object, index: 0 }, 1).unwrap();
    let mut far = doc.object(id).unwrap().clone();
    far.kind = label(1e12);
    let before = doc.clone();
    assert_eq!(
        doc.apply(Command::Replace { object: far }, 2),
        Err(CommandError::InvalidValue)
    );
    assert_eq!(doc, before);
}
