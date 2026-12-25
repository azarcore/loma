//! Houses saved before version 4 (walls as chains, openings by segment)
//! open with one wall per straight piece and everything in the same place.

use loma_core::geometry::{Point, Segment, Shape};
use loma_core::io::{from_json, to_json};
use loma_core::model::{Document, Object, ObjectId, ObjectKind};
use loma_core::query::opening_span;
use serde_json::{Value, json};
use uuid::Uuid;

fn p(x: f64, y: f64) -> Point {
    Point::new(x, y)
}

fn id(n: u128) -> String {
    Uuid::from_u128(n).to_string()
}

fn object(doc: &Value, n: u128, name: &str, kind: Value) -> Value {
    json!({
        "id": id(n), "name": name, "kind": kind,
        "style": serde_json::to_value(loma_core::model::Style::default()).unwrap(),
        "layer": doc["layers"][0]["id"], "locked": true, "revision": 7, "modified": 42,
    })
}

/// A version 3 file with one wall (id 1) and openings (ids 10, 11, …) given
/// as (segment, at).
fn v3(shape: &Shape, openings: &[(usize, f64)]) -> String {
    let mut v: Value =
        serde_json::from_str(&to_json(&Document::new("Old house", 0)).unwrap()).unwrap();
    let wall = json!({
        "type": "wall", "shape": serde_json::to_value(shape).unwrap(),
        "thickness": 300.0, "height": 2500.0,
    });
    let mut objects = vec![object(&v, 1, "Outer wall", wall)];
    for (i, (segment, at)) in openings.iter().enumerate() {
        let kind = json!({
            "type": "opening", "wall": id(1), "segment": segment, "at": at, "width": 800.0,
            "kind": {"type": "window", "sill": 900.0, "head": 2100.0},
        });
        objects.push(object(&v, 10 + i as u128, "Window", kind));
    }
    v["objects"] = objects.into();
    v["schema_version"] = 3.into();
    v.to_string()
}

fn walls(d: &Document) -> Vec<(&Object, Point, Point)> {
    d.objects
        .iter()
        .filter_map(|o| match o.kind {
            ObjectKind::Wall { start, end, .. } => Some((o, start, end)),
            _ => None,
        })
        .collect()
}

fn piece(n: usize) -> ObjectId {
    ObjectId(Uuid::new_v5(
        &Uuid::from_u128(1),
        format!("wall-piece-{n}").as_bytes(),
    ))
}

/// Where an opening is: the wall it's on and its centre.
fn place(d: &Document, n: u128) -> (ObjectId, Point) {
    let o = d.object(ObjectId(Uuid::from_u128(n))).expect("kept");
    let ObjectKind::Opening { on, .. } = &o.kind else {
        panic!("{o:?}")
    };
    let s = opening_span(d, &o.kind).unwrap();
    (on.wall, s.a.midpoint(s.b))
}

#[test]
fn upgrade_splits_an_open_chain() {
    let chain = Shape::polyline(
        &[p(0., 0.), p(4000., 0.), p(4000., 3000.), p(0., 5000.)],
        false,
    );
    let d = from_json(&v3(&chain, &[])).unwrap();
    let w = walls(&d);
    assert_eq!(
        w.iter().map(|(_, a, b)| (*a, *b)).collect::<Vec<_>>(),
        [
            (p(0., 0.), p(4000., 0.)),
            (p(4000., 0.), p(4000., 3000.)),
            (p(4000., 3000.), p(0., 5000.)),
        ]
    );
    assert_eq!(
        w.iter().map(|(o, ..)| o.id).collect::<Vec<_>>(),
        [ObjectId(Uuid::from_u128(1)), piece(2), piece(3)]
    );
    for (o, ..) in &w {
        assert_eq!(o.name, "Outer wall");
        assert_eq!(o.layer, d.layers[0].id);
        assert!(o.locked);
        assert!(
            matches!(o.kind, ObjectKind::Wall { thickness, height, .. } if thickness == 300. && height == 2500.)
        );
    }
}

#[test]
fn upgrade_closes_a_closed_chain() {
    let d = from_json(&v3(&Shape::rect(Point::ZERO, 5000., 4000.), &[])).unwrap();
    let w = walls(&d);
    assert_eq!(w.len(), 4);
    assert_eq!((w[3].1, w[3].2), (p(0., 4000.), p(0., 0.)));
}

#[test]
fn upgrade_moves_openings_to_their_piece() {
    let rect = Shape::rect(Point::ZERO, 5000., 4000.);
    let d = from_json(&v3(&rect, &[(0, 1000.), (2, 800.), (3, 1500.)])).unwrap();
    assert_eq!(place(&d, 10), (ObjectId(Uuid::from_u128(1)), p(1000., 0.)));
    assert_eq!(place(&d, 11), (piece(3), p(4200., 4000.)));
    assert_eq!(place(&d, 12), (piece(4), p(0., 2500.)));
    // openings still come after (are drawn over) their walls
    assert!(matches!(d.objects[4].kind, ObjectKind::Opening { .. }));
}

#[test]
fn upgrade_drops_tiny_pieces_and_keeps_their_openings() {
    let chain = Shape::polyline(
        &[
            p(0., 0.),
            p(3000., 0.),
            p(3000.5, 0.),
            p(3000.5, 2000.),
            p(3000.5, 2000.4),
        ],
        false,
    );
    let d = from_json(&v3(&chain, &[(1, 0.2), (3, 0.2)])).unwrap();
    assert_eq!(walls(&d).len(), 2);
    // on to the next piece; the last tiny piece's goes back to the one before
    assert_eq!(place(&d, 10), (piece(3), p(3000.5, 400.)));
    assert_eq!(place(&d, 11), (piece(3), p(3000.5, 1600.)));
}

#[test]
fn curved_pieces_become_straight() {
    let mut s = Shape::polyline(&[p(0., 0.), p(2000., 0.), p(2000., 2000.)], false);
    s.segments[0] = Segment::Arc {
        to: p(2000., 0.),
        sweep: 1.0,
    };
    let d = from_json(&v3(&s, &[(0, 900.)])).unwrap();
    assert_eq!((walls(&d)[0].1, walls(&d)[0].2), (p(0., 0.), p(2000., 0.)));
    assert_eq!(place(&d, 10).1, p(900., 0.));
}

#[test]
fn openings_with_no_wall_or_segment_are_dropped() {
    let d = from_json(&v3(&Shape::rect(Point::ZERO, 5000., 4000.), &[(4, 1000.)])).unwrap();
    assert_eq!(d.objects.len(), 4);
}

#[test]
fn upgrade_is_deterministic() {
    let file = v3(&Shape::rect(Point::ZERO, 5000., 4000.), &[(2, 800.)]);
    assert_eq!(from_json(&file).unwrap(), from_json(&file).unwrap());
}

#[test]
fn an_upgraded_house_saves_as_version_4_and_reopens_the_same() {
    let d = from_json(&v3(&Shape::rect(Point::ZERO, 5000., 4000.), &[(2, 800.)])).unwrap();
    let saved = to_json(&d).unwrap();
    let v: Value = serde_json::from_str(&saved).unwrap();
    assert_eq!(v["schema_version"], 4);
    assert_eq!(from_json(&saved).unwrap(), d);
}

#[test]
fn version_2_houses_upgrade_too() {
    let mut v: Value =
        serde_json::from_str(&v3(&Shape::rect(Point::ZERO, 5000., 4000.), &[(1, 900.)])).unwrap();
    v["schema_version"] = 2.into();
    let d = from_json(&v.to_string()).unwrap();
    assert_eq!(walls(&d).len(), 4);
    assert_eq!(place(&d, 10), (piece(2), p(5000., 900.)));
}

#[test]
fn a_broken_wall_is_an_error_not_a_crash() {
    let mut v: Value =
        serde_json::from_str(&v3(&Shape::rect(Point::ZERO, 5000., 4000.), &[])).unwrap();
    v["objects"][0]["kind"]["shape"] = "nonsense".into();
    assert!(from_json(&v.to_string()).is_err());
}
