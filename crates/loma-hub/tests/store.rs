//! The Hub's store: devices, readings, history and pairing.

use loma_hub::pairing::Throttle;
use loma_hub::store::{Announce, DeviceState, ReadingKind, Store};

const MIN: i64 = 60_000;
const DAY: i64 = 86_400_000;

fn bed() -> Announce {
    Announce {
        name: "Bed sensor".into(),
        model: "H&T".into(),
        brand: "demo".into(),
        readings: vec![ReadingKind::Moisture, ReadingKind::Battery],
        switch: false,
        kind: None,
    }
}

#[test]
fn announce_record_and_list() {
    let s = Store::memory().unwrap();
    s.announce("demo-bed", bed(), 1).unwrap();
    s.record("demo-bed", ReadingKind::Moisture, 31.0, 10)
        .unwrap();
    s.record("demo-bed", ReadingKind::Moisture, 32.5, 20)
        .unwrap();
    s.record("demo-bed", ReadingKind::Battery, 96.0, 15)
        .unwrap();
    let d = s.devices().unwrap();
    assert_eq!(d.len(), 1);
    assert_eq!(d[0].id, "demo-bed");
    assert_eq!(d[0].state, DeviceState::New);
    let mut last = d[0].last.clone();
    last.sort_by_key(|l| l.0 as u8);
    assert_eq!(
        last,
        vec![
            (ReadingKind::Moisture, 32.5, 20),
            (ReadingKind::Battery, 96.0, 15)
        ]
    );
}

#[test]
fn readings_before_the_announce_are_kept() {
    let s = Store::memory().unwrap();
    s.record("shelly-1", ReadingKind::Temperature, 18.0, 5)
        .unwrap();
    assert!(s.devices().unwrap().is_empty());
    s.announce(
        "shelly-1",
        Announce {
            name: "Shed".into(),
            model: "H&T".into(),
            brand: "shelly".into(),
            readings: vec![ReadingKind::Temperature],
            switch: false,
            kind: None,
        },
        6,
    )
    .unwrap();
    assert_eq!(
        s.devices().unwrap()[0].last,
        vec![(ReadingKind::Temperature, 18.0, 5)]
    );
}

#[test]
fn a_rename_and_state_survive_a_new_announce() {
    let s = Store::memory().unwrap();
    s.announce("demo-bed", bed(), 1).unwrap();
    s.set_device(
        "demo-bed",
        Some("North bed".into()),
        Some(DeviceState::Hidden),
    )
    .unwrap();
    s.announce("demo-bed", bed(), 2).unwrap();
    let d = &s.devices().unwrap()[0];
    assert_eq!(
        (d.name.as_str(), d.state),
        ("North bed", DeviceState::Hidden)
    );
    // hidden devices keep recording
    s.record("demo-bed", ReadingKind::Moisture, 40.0, 3)
        .unwrap();
    assert_eq!(s.devices().unwrap()[0].last[0].1, 40.0);
    assert!(s.set_device("nope", None, None).is_err());
}

#[test]
fn history_is_thinned_to_300_points_keeping_the_average() {
    let s = Store::memory().unwrap();
    s.announce("demo-bed", bed(), 0).unwrap();
    let n = 10_000;
    let mut sum = 0.0;
    for i in 0..n {
        let v = 20.0 + (i as f64 * 0.37).sin() * 10.0 + (i % 7) as f64;
        sum += v;
        s.record(
            "demo-bed",
            ReadingKind::Moisture,
            v,
            i as i64 * (7 * DAY / n as i64),
        )
        .unwrap();
    }
    let h = s
        .history("demo-bed", ReadingKind::Moisture, 0, 7 * DAY)
        .unwrap();
    assert!(h.len() <= 300 && h.len() > 250, "{}", h.len());
    assert!(h.windows(2).all(|w| w[0].0 < w[1].0));
    let avg: f64 = h.iter().map(|p| p.1).sum::<f64>() / h.len() as f64;
    assert!((avg - sum / n as f64).abs() < (sum / n as f64) * 0.01);
    // a short range comes back as it was recorded
    let few = s
        .history(
            "demo-bed",
            ReadingKind::Moisture,
            0,
            5 * (7 * DAY / n as i64),
        )
        .unwrap();
    assert_eq!(few.len(), 6);
}

#[test]
fn prune_drops_readings_older_than_a_year() {
    let s = Store::memory().unwrap();
    let now = 400 * DAY;
    s.record("d", ReadingKind::Rain, 1.0, now - 366 * DAY)
        .unwrap();
    s.record("d", ReadingKind::Rain, 2.0, now - 364 * DAY)
        .unwrap();
    assert_eq!(s.prune(now).unwrap(), 1);
    assert_eq!(
        s.history("d", ReadingKind::Rain, 0, now).unwrap(),
        vec![(now - 364 * DAY, 2.0)]
    );
}

#[test]
fn pairing_codes_are_single_use_and_expire() {
    let s = Store::memory().unwrap();
    let code = s.new_code(0).unwrap();
    assert_eq!(code.len(), 6);
    assert!(code.chars().all(|c| c.is_ascii_digit()));
    assert_eq!(s.pair("000000x", "x", 1).unwrap(), None);
    let key = s.pair(&code, "iPhone", MIN).unwrap().expect("a key");
    assert_eq!(s.pair(&code, "again", MIN).unwrap(), None, "single use");
    assert!(s.check_key(&key).unwrap().is_some());
    assert!(s.check_key("not-a-key").unwrap().is_none());
    // expiry and replacement
    let old = s.new_code(0).unwrap();
    let newer = s.new_code(1).unwrap();
    if old != newer {
        assert_eq!(s.pair(&old, "x", 2).unwrap(), None, "replaced");
    }
    assert_eq!(s.pair(&newer, "x", 11 * MIN).unwrap(), None, "expired");
    // the open code, for the Hub page
    let c = s.new_code(20 * MIN).unwrap();
    assert_eq!(s.open_code(21 * MIN).unwrap().as_deref(), Some(c.as_str()));
    assert_eq!(s.open_code(31 * MIN).unwrap(), None);
}

#[test]
fn keys_survive_a_restart_and_can_be_removed() {
    let dir = std::env::temp_dir().join(format!("loma-hub-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("hub.sqlite");
    let _ = std::fs::remove_file(&path);
    let key = {
        let s = Store::open(&path).unwrap();
        s.announce("demo-bed", bed(), 1).unwrap();
        s.set_setting("mqtt-password", "secret").unwrap();
        let code = s.new_code(0).unwrap();
        s.pair(&code, "Laptop", 1).unwrap().unwrap()
    };
    let s = Store::open(&path).unwrap();
    let id = s.check_key(&key).unwrap().expect("kept across a restart");
    assert_eq!(s.devices().unwrap().len(), 1);
    assert_eq!(
        s.setting("mqtt-password").unwrap().as_deref(),
        Some("secret")
    );
    let keys = s.keys().unwrap();
    assert_eq!(keys.len(), 1);
    assert_eq!(keys[0].1, "Laptop");
    s.remove_key(id).unwrap();
    assert!(s.check_key(&key).unwrap().is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn wrong_codes_are_slowed_down() {
    let mut t = Throttle::default();
    for i in 0..5 {
        assert!(t.allow(i * 1000), "attempt {i}");
        t.wrong(i * 1000);
    }
    assert!(!t.allow(10_000));
    assert!(t.allow(61_000));
}
