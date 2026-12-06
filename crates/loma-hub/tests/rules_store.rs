//! Rules, their events and the Hub's place, stored.

use loma_core::model::GeoPoint;
use loma_hub::rules::{
    Action, Outcome, Place, Rule, RuleEvent, RuleState, SunEvent, Until, When, validate,
};
use loma_hub::store::{Announce, ReadingKind, Store};

fn store() -> Store {
    let s = Store::memory().unwrap();
    let a = |name: &str, switch: bool, readings: Vec<ReadingKind>| Announce {
        name: name.into(),
        model: String::new(),
        brand: "demo".into(),
        readings,
        switch,
        kind: None,
    };
    s.announce("valve", a("Bed valve", true, vec![]), 0)
        .unwrap();
    s.announce("light", a("Porch light", true, vec![]), 0)
        .unwrap();
    s.announce(
        "soil",
        a("Bed sensor", false, vec![ReadingKind::Moisture]),
        0,
    )
    .unwrap();
    s
}

fn morning() -> Rule {
    Rule {
        id: 0,
        name: "Morning watering".into(),
        switch: "valve".into(),
        when: When::Time {
            times: vec![(6, 0)],
            days: vec![],
        },
        action: Action::On {
            until: Some(Until::Minutes { minutes: 10 }),
        },
        paused: false,
        paused_reason: None,
    }
}

#[test]
fn rules_round_trip_and_update() {
    let s = store();
    let id = s.add_rule(&morning()).unwrap();
    let porch = Rule {
        name: "Porch light".into(),
        switch: "light".into(),
        when: When::Sun {
            event: SunEvent::Sunset,
            offset_min: -15,
        },
        action: Action::On {
            until: Some(Until::Time { at: (23, 0) }),
        },
        ..morning()
    };
    let id2 = s.add_rule(&porch).unwrap();
    let rules = s.rules().unwrap();
    assert_eq!(rules.len(), 2);
    assert_eq!(rules[0], Rule { id, ..morning() });
    assert_eq!(rules[1], Rule { id: id2, ..porch });

    let mut changed = Rule { id, ..morning() };
    changed.name = "Early watering".into();
    s.update_rule(&changed).unwrap();
    s.set_paused(id, true, Some("because".into())).unwrap();
    let r = s.rules().unwrap().remove(0);
    assert_eq!(r.name, "Early watering");
    assert!(r.paused);
    assert_eq!(r.paused_reason.as_deref(), Some("because"));

    let st = RuleState {
        last_fired: Some(5),
        strikes: 2,
        last_due: Some(4),
    };
    s.set_rule_state(id, &st).unwrap();
    assert_eq!(s.rule_state(id).unwrap(), st);
    assert_eq!(s.rule_state(id2).unwrap(), RuleState::default());
}

#[test]
fn bad_rules_are_refused() {
    let s = store();
    assert_eq!(validate(&morning(), &s), Ok(()));
    let off_valve = Rule {
        action: Action::Off,
        ..morning()
    };
    assert!(validate(&off_valve, &s).is_err());
    let long_valve = Rule {
        action: Action::On {
            until: Some(Until::Minutes { minutes: 121 }),
        },
        ..morning()
    };
    assert!(validate(&long_valve, &s).is_err());
    let endless_valve = Rule {
        action: Action::On { until: None },
        ..morning()
    };
    assert!(validate(&endless_valve, &s).is_err());
    let long_light = Rule {
        switch: "light".into(),
        action: Action::On {
            until: Some(Until::Minutes { minutes: 1441 }),
        },
        ..morning()
    };
    assert!(validate(&long_light, &s).is_err());
    let light_off = Rule {
        switch: "light".into(),
        action: Action::Off,
        ..morning()
    };
    assert_eq!(validate(&light_off, &s), Ok(()));
    let bad_time = Rule {
        when: When::Time {
            times: vec![(24, 0)],
            days: vec![],
        },
        ..morning()
    };
    assert!(validate(&bad_time, &s).is_err());
    let no_switch = Rule {
        switch: "soil".into(),
        ..morning()
    };
    assert!(validate(&no_switch, &s).is_err());
    let wrong_reading = Rule {
        when: When::Sensor {
            device: "soil".into(),
            kind: ReadingKind::Temperature,
            below: true,
            level: 30.0,
            rest_h: 6,
            hours: None,
        },
        ..morning()
    };
    assert!(validate(&wrong_reading, &s).is_err());
    let unnamed = Rule {
        name: " ".into(),
        ..morning()
    };
    assert!(validate(&unnamed, &s).is_err());
    for _ in 0..50 {
        s.add_rule(&morning()).unwrap();
    }
    assert!(validate(&morning(), &s).is_err(), "at most 50 rules");
}

#[test]
fn place_rejects_unknown_zone() {
    let s = store();
    assert_eq!(s.place().unwrap(), Place::default());
    let p = Place {
        time_zone: Some("Europe/Amsterdam".into()),
        location: Some(GeoPoint {
            lat: 52.37,
            lon: 4.9,
        }),
    };
    s.set_place(&p).unwrap();
    assert_eq!(s.place().unwrap(), p);
    let bad = Place {
        time_zone: Some("Mars/Olympus".into()),
        location: None,
    };
    assert!(s.set_place(&bad).is_err());
    assert_eq!(s.place().unwrap(), p, "kept");
}

#[test]
fn removing_a_rule_keeps_its_events() {
    let s = store();
    let id = s.add_rule(&morning()).unwrap();
    s.log_rule(&RuleEvent {
        rule: id,
        at: 10,
        outcome: Outcome::Switched,
    })
    .unwrap();
    s.log_rule(&RuleEvent {
        rule: id,
        at: 20,
        outcome: Outcome::Skipped {
            reason: "already on".into(),
        },
    })
    .unwrap();
    s.remove_rule(id).unwrap();
    assert!(s.rules().unwrap().is_empty());
    let ev = s.rule_events(id, 0, 100).unwrap();
    assert_eq!(ev.len(), 2);
    assert_eq!(
        ev[1].outcome,
        Outcome::Skipped {
            reason: "already on".into()
        }
    );
    // a year later they're pruned with the readings
    s.prune(20 + 366 * 86_400_000).unwrap();
    assert!(s.rule_events(id, 0, i64::MAX).unwrap().is_empty());
}

#[test]
fn pause_all_and_last_seen_are_kept() {
    let s = store();
    assert!(!s.paused_all().unwrap());
    s.set_paused_all(true).unwrap();
    assert!(s.paused_all().unwrap());
    assert_eq!(s.last_seen().unwrap(), None);
    s.set_last_seen(1234).unwrap();
    assert_eq!(s.last_seen().unwrap(), Some(1234));
}

#[test]
fn sensor_off_rules_and_sun_without_a_place_are_refused() {
    let s = store();
    let sensor_off = Rule {
        switch: "light".into(),
        when: When::Sensor {
            device: "soil".into(),
            kind: ReadingKind::Moisture,
            below: true,
            level: 30.0,
            rest_h: 6,
            hours: None,
        },
        action: Action::Off,
        ..morning()
    };
    assert!(validate(&sensor_off, &s).is_err());
    let sunset = Rule {
        switch: "light".into(),
        when: When::Sun {
            event: SunEvent::Sunset,
            offset_min: 0,
        },
        action: Action::On {
            until: Some(Until::Time { at: (23, 0) }),
        },
        ..morning()
    };
    let until_sunrise = Rule {
        switch: "light".into(),
        action: Action::On {
            until: Some(Until::Sun {
                event: SunEvent::Sunrise,
                offset_min: 0,
            }),
        },
        ..morning()
    };
    assert!(validate(&sunset, &s).is_err(), "no place yet");
    assert!(validate(&until_sunrise, &s).is_err(), "no place yet");
    let here = Place {
        time_zone: Some("Europe/Amsterdam".into()),
        location: Some(GeoPoint {
            lat: 52.37,
            lon: 4.9,
        }),
    };
    s.set_place(&here).unwrap();
    assert_eq!(validate(&sunset, &s), Ok(()));
    s.add_rule(&sunset).unwrap();
    // the place can't be taken away while a rule needs the sun
    let no_loc = Place {
        location: None,
        ..here.clone()
    };
    assert!(s.set_place(&no_loc).is_err());
    assert_eq!(s.place().unwrap(), here);
}
