//! Stairs change nothing for a design that has none: what is drawn is what
//! was drawn before Loma knew them.

use loma_core::geometry::Point;
use loma_core::io::from_json;
use loma_core::model::{Document, FloorFinish, Object, ObjectKind};
use loma_core::query::floor_view;
use loma_editor::render::scene;

/// The house of the version 5 sample, with a room on both floors.
fn house() -> Document {
    let mut d = from_json(include_str!(
        "../../loma-core/tests/fixtures/house_v5.loma.json"
    ))
    .unwrap();
    for floor in [None, Some(d.storeys[0].id)] {
        let outer = [(150., 150.), (4850., 150.), (5400., 3850.), (150., 3850.)];
        let hole = [
            (1000., 1000.),
            (1500., 1000.),
            (1500., 1500.),
            (1000., 1500.),
        ];
        let ring =
            |r: [(f64, f64); 4]| loma_core::geometry::Shape::polyline(&r.map(Point::from), true);
        let kind = ObjectKind::Room {
            shape: ring(outer),
            holes: vec![ring(hole)],
            floor: FloorFinish::Tile,
            height: 2400.,
            seed: None,
        };
        let mut room = Object::new("Kitchen", kind, d.layers[0].id);
        room.storey = floor;
        d.objects.insert(0, room);
    }
    d
}

/// FNV-1a, of everything drawn but the ids.
fn print_of(d: &Document) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for it in scene(d, &[]) {
        for b in format!(
            "{:?} {:?} {:?} {}\n",
            it.shape, it.fill, it.stroke, it.class
        )
        .bytes()
        {
            h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
    }
    h
}

#[test]
fn a_house_without_stairs_is_drawn_as_before() {
    let d = house();
    let floors = [None, Some(d.storeys[0].id)];
    let got = floors.map(|f| print_of(&floor_view(&d, f)));
    assert_eq!(got, [12529453691313532710, 15823729693963077993]);
}
