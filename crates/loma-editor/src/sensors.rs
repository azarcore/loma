//! Readings from the Loma Hub as Loma shows them.

use loma_core::model::{Object, ObjectKind};
use loma_core::units::UnitSystem;

/// How old a reading may be before its pin shows "last seen" (ms).
pub const STALE_MS: i64 = 2 * 3_600_000;

fn thousands(n: f64) -> String {
    let s = format!("{}", n.round() as i64);
    let (sign, digits) = s.strip_prefix('-').map_or(("", s.as_str()), |d| ("-", d));
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    format!("{sign}{out}")
}

fn one_place(v: f64) -> String {
    let r = (v * 10.0).round() / 10.0;
    if r.fract() == 0.0 {
        format!("{}", r as i64)
    } else {
        format!("{r:.1}")
    }
}

/// A reading as people read it: `32%`, `18.5 °C` (or °F in imperial designs),
/// `1,234 lx`, `2.5 mm`.
pub fn format_reading(kind: &str, value: f64, units: UnitSystem) -> String {
    match (kind, units) {
        ("moisture" | "humidity" | "battery", _) => format!("{}%", value.round() as i64),
        ("temperature", UnitSystem::Metric) => format!("{} °C", one_place(value)),
        ("temperature", UnitSystem::Imperial) => {
            format!("{} °F", one_place(value * 9.0 / 5.0 + 32.0))
        }
        ("light", _) => format!("{} lx", thousands(value)),
        ("rain", UnitSystem::Metric) => format!("{} mm", one_place(value)),
        ("rain", UnitSystem::Imperial) => format!("{} in", one_place(value / 25.4)),
        ("power", _) => format!("{} W", thousands(value)),
        _ => one_place(value),
    }
}

/// True when a reading taken at `at` is too old to show as current.
pub fn stale(at: i64, now: i64) -> bool {
    now - at > STALE_MS
}

/// The reading a new pin shows: moisture, else temperature, else the first
/// that isn't the battery, else the battery.
pub fn default_reading(readings: &[String]) -> Option<String> {
    ["moisture", "temperature"]
        .iter()
        .find(|k| readings.iter().any(|r| r == *k))
        .map(|k| k.to_string())
        .or_else(|| readings.iter().find(|r| *r != "battery").cloned())
        .or_else(|| readings.first().cloned())
}

/// A sensor showing another of its readings on its pin.
pub fn with_reading(o: &Object, kind: &str) -> Object {
    let mut out = o.clone();
    if let ObjectKind::Sensor { reading, .. } = &mut out.kind {
        *reading = Some(kind.to_string());
    }
    out
}

/// A sensor pointed at another device on the Hub, staying where it is.
pub fn relinked(o: &Object, device_id: &str) -> Object {
    let mut out = o.clone();
    if let ObjectKind::Sensor { device, .. } = &mut out.kind {
        *device = device_id.to_string();
    }
    out
}

/// Minutes a watering run (or an "off after") can be chosen from.
pub const RUN_CHOICES: [u32; 5] = [5, 10, 15, 30, 60];

/// Time left on a run: "10:01 left", "45 s left".
pub fn countdown(ends: i64, now: i64) -> String {
    let s = ((ends - now).max(0) + 999) / 1000;
    if s >= 60 {
        format!("{}:{:02} left", s / 60, s % 60)
    } else {
        format!("{s} s left")
    }
}

/// "5 min ago", "3 h ago", "2 days ago".
pub fn ago(at: i64, now: i64) -> String {
    let min = (now - at).max(0) / 60_000;
    match min {
        0 => "just now".into(),
        1..=59 => format!("{min} min ago"),
        60..=2879 => format!("{} h ago", min / 60),
        _ => format!("{} days ago", min / 1440),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use loma_core::units::UnitSystem::{Imperial, Metric};

    #[test]
    fn readings_read_naturally() {
        assert_eq!(format_reading("moisture", 32.46, Metric), "32%");
        assert_eq!(format_reading("humidity", 61.0, Imperial), "61%");
        assert_eq!(format_reading("battery", 96.0, Metric), "96%");
        assert_eq!(format_reading("temperature", 18.53, Metric), "18.5 °C");
        assert_eq!(format_reading("temperature", 20.0, Imperial), "68 °F");
        assert_eq!(format_reading("light", 1234.0, Metric), "1,234 lx");
        assert_eq!(format_reading("rain", 2.46, Metric), "2.5 mm");
        assert_eq!(format_reading("rain", 25.4, Imperial), "1 in");
        assert_eq!(format_reading("wetness", 1.0, Metric), "1");
    }

    #[test]
    fn a_reading_is_stale_after_two_hours() {
        let h = 3_600_000;
        assert!(!stale(0, 2 * h));
        assert!(stale(0, 2 * h + 1));
    }

    #[test]
    fn the_pin_shows_moisture_then_temperature_then_the_first() {
        let k = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            default_reading(&k(&["battery", "temperature", "moisture"])).as_deref(),
            Some("moisture")
        );
        assert_eq!(
            default_reading(&k(&["battery", "temperature"])).as_deref(),
            Some("temperature")
        );
        assert_eq!(
            default_reading(&k(&["light", "battery"])).as_deref(),
            Some("light")
        );
        assert_eq!(
            default_reading(&k(&["battery"])).as_deref(),
            Some("battery")
        );
        assert_eq!(default_reading(&[]), None);
    }

    #[test]
    fn last_seen_reads_naturally() {
        let m = 60_000;
        assert_eq!(ago(0, 30_000), "just now");
        assert_eq!(ago(0, 5 * m), "5 min ago");
        assert_eq!(ago(0, 3 * 60 * m), "3 h ago");
        assert_eq!(ago(0, 49 * 60 * m), "2 days ago");
    }

    #[test]
    fn the_place_tool_puts_a_sensor_where_clicked() {
        use crate::test_util::{NO, click, state_with};
        use crate::tools::ToolKind;
        use loma_core::geometry::Point;
        use loma_core::model::ObjectKind;
        let mut s = state_with(vec![]);
        s.set_tool(ToolKind::PlaceSensor {
            device: "demo-bed".into(),
            name: "Bed sensor".into(),
            reading: Some("moisture".into()),
        });
        click(&mut s, Point::new(1000., 1000.), NO);
        assert_eq!(s.doc().objects.len(), 1);
        let o = &s.doc().objects[0];
        assert_eq!(o.name, "Bed sensor");
        assert!(
            matches!(&o.kind, ObjectKind::Sensor { device, reading: Some(r), position }
            if device == "demo-bed" && r == "moisture" && *position == Point::new(1000., 1000.))
        );
        assert_eq!(s.selection, vec![o.id]);
        assert_eq!(s.tool(), &ToolKind::Select);
    }

    #[test]
    fn a_placed_sensor_is_drawn_as_a_pin() {
        use crate::render::{RenderShape, scene};
        use crate::test_util::doc_with;
        use loma_core::geometry::Point;
        use loma_core::model::ObjectKind;
        let d = doc_with(vec![ObjectKind::Sensor {
            device: "demo-bed".into(),
            reading: Some("moisture".into()),
            position: Point::new(500., 700.),
        }]);
        let items = scene(&d, &[]);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].class, "sensor");
        assert_eq!(
            items[0].shape,
            RenderShape::Pin {
                at: Point::new(500., 700.),
                device: "demo-bed".into(),
                reading: Some("moisture".into())
            }
        );
    }

    #[test]
    fn a_sensor_can_show_another_reading_or_be_relinked() {
        use loma_core::geometry::Point;
        use loma_core::model::{LayerId, Object, ObjectKind};
        let o = Object::new(
            "Bed",
            ObjectKind::Sensor {
                device: "demo-bed".into(),
                reading: None,
                position: Point::new(1., 2.),
            },
            LayerId::new(),
        );
        let t = with_reading(&o, "temperature");
        assert!(
            matches!(&t.kind, ObjectKind::Sensor { reading: Some(r), .. } if r == "temperature")
        );
        let l = relinked(&t, "shelly-a8032ab12345");
        assert!(
            matches!(&l.kind, ObjectKind::Sensor { device, reading: Some(r), position }
            if device == "shelly-a8032ab12345" && r == "temperature" && *position == Point::new(1., 2.))
        );
    }

    #[test]
    fn fitting_a_plan_with_just_a_sensor_shows_some_ground() {
        use crate::test_util::state_with;
        use loma_core::geometry::Point;
        use loma_core::model::ObjectKind;
        let mut s = state_with(vec![ObjectKind::Sensor {
            device: "demo-bed".into(),
            reading: None,
            position: Point::new(500., 700.),
        }]);
        s.fit_to_content();
        // the 1000 px wide view shows at least 10 m
        assert!(
            s.viewport.px_to_mm(1000.) >= 10_000.,
            "{}",
            s.viewport.px_to_mm(1000.)
        );
    }

    #[test]
    fn power_and_countdowns_read_naturally() {
        assert_eq!(format_reading("power", 34.4, Metric), "34 W");
        assert_eq!(format_reading("power", 1534.0, Imperial), "1,534 W");
        assert_eq!(countdown(601_000, 0), "10:01 left");
        assert_eq!(countdown(45_000, 0), "45 s left");
        assert_eq!(countdown(0, 5_000), "0 s left");
        assert_eq!(RUN_CHOICES, [5, 10, 15, 30, 60]);
    }

    #[test]
    fn a_tap_in_care_selects_a_placed_device() {
        use crate::state::Mode;
        use crate::test_util::state_with;
        use loma_core::geometry::Point;
        use loma_core::model::ObjectKind;
        let mut s = state_with(vec![ObjectKind::Sensor {
            device: "demo-valve".into(),
            reading: None,
            position: Point::new(1000., 1000.),
        }]);
        s.set_mode(Mode::Garden);
        s.garden_tap(Point::new(1000., 1000.), false);
        assert_eq!(s.selection, vec![s.doc().objects[0].id]);
    }

    #[test]
    fn a_click_selects_a_placed_device() {
        use crate::test_util::{NO, click, state_with};
        use loma_core::geometry::Point;
        use loma_core::model::ObjectKind;
        let mut s = state_with(vec![ObjectKind::Sensor {
            device: "demo-valve".into(),
            reading: None,
            position: Point::new(1000., 1000.),
        }]);
        click(&mut s, Point::new(1050., 1000.), NO);
        assert_eq!(s.selection, vec![s.doc().objects[0].id]);
    }
}
