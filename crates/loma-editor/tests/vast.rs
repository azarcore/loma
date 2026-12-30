//! The largest sizes a design may have never keep Loma busy: such a design is
//! opened again at every start.

use loma_core::geometry::Point;
use loma_core::model::{Document, Object, ObjectKind};
use loma_core::query::outer_walls;
use loma_core::units::LONGEST;
use loma_editor::{catalog, list, render};
use std::sync::mpsc;
use std::time::Duration;

/// Run `f`, or fail if it takes far longer than it ever should.
fn soon<T: Send + 'static>(what: &str, f: impl FnOnce() -> T + Send + 'static) -> T {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || tx.send(f()));
    rx.recv_timeout(Duration::from_secs(5))
        .unwrap_or_else(|_| panic!("{what} takes too long"))
}

#[test]
fn furniture_of_any_size_is_drawn_simply() {
    for def in catalog::furniture() {
        let kind = ObjectKind::Furniture {
            catalog_id: def.id.to_string(),
            center: Point::ZERO,
            width: 1e8,
            depth: 1e8,
            height: 800.0,
            rotation: 0.0,
        };
        let marks = render::furniture_marks(&kind, def.symbol);
        assert!(marks.len() < 20_000, "{}: {}", def.id, marks.len());
    }
}

#[test]
fn a_vast_room_is_worked_out_soon() {
    let mut doc = Document::new("g", 0);
    let layer = doc.layers[0].id;
    let far = LONGEST;
    let corners = [(0.0, 0.0), (far, 0.0), (far, 4000.0), (0.0, 4000.0)];
    for i in 0..4 {
        let at = |(x, y): (f64, f64)| Point::new(x, y);
        let kind = ObjectKind::Wall {
            start: at(corners[i]),
            end: at(corners[(i + 1) % 4]),
            thickness: 200.0,
            height: 2500.0,
        };
        doc.objects.push(Object::new("wall", kind, layer));
    }
    let d = doc.clone();
    assert_eq!(soon("outer walls", move || outer_walls(&d, None)).len(), 4);
    let d = doc.clone();
    soon("the plan", move || render::scene(&d, &[]).len());
    soon("the list", move || list::garden_list(&doc, 50.0).len());
}
