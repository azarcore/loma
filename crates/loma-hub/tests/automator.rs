//! The Automator: which rules fire, which are skipped, and why.

use std::sync::Arc;

use jiff::civil::date;
use jiff::tz::TimeZone;
use loma_core::model::GeoPoint;
use loma_hub::automator::{Automator, RuleOut};
use loma_hub::rules::{Action, Outcome, Place, Rule, SunEvent, Until, When};
use loma_hub::schedule::next_due;
use loma_hub::store::{Announce, ReadingKind, Store, Who};
use loma_hub::switcher::{Command, Switcher};

const S: i64 = 1000;
const MIN: i64 = 60 * S;
const HOUR: i64 = 60 * MIN;

fn utc(y: i16, m: i8, d: i8, h: i8, mi: i8) -> i64 {
    date(y, m, d)
        .at(h, mi, 0, 0)
        .to_zoned(TimeZone::UTC)
        .unwrap()
        .timestamp()
        .as_millisecond()
}

fn place() -> Place {
    Place {
        time_zone: Some("Europe/Amsterdam".into()),
        location: Some(GeoPoint {
            lat: 52.37,
            lon: 4.9,
        }),
    }
}

fn setup() -> (Arc<Store>, Switcher, Automator) {
    let s = Arc::new(Store::memory().unwrap());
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
    s.set_place(&place()).unwrap();
    let sw = Switcher::new(s.clone());
    let auto = Automator::new(s.clone());
    (s, sw, auto)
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

fn dry_bed() -> Rule {
    Rule {
        name: "Dry bed".into(),
        when: When::Sensor {
            device: "soil".into(),
            kind: ReadingKind::Moisture,
            below: true,
            level: 30.0,
            rest_h: 6,
            hours: None,
        },
        ..morning()
    }
}

fn valve_on(c: &[Command]) -> bool {
    c.iter().any(|c| c.device == "valve" && c.on)
}

/// The valve opens when asked and the Hub closes it at the end of its run.
fn water(sw: &mut Switcher, at: i64) {
    sw.device_state("valve", true, at + S);
    sw.tick(at + 11 * MIN);
    sw.device_state("valve", false, at + 11 * MIN + S);
}

// 6:00 in Amsterdam on 10 January 2026 is 05:00 UTC
const JAN10_6: (i16, i8, i8, i8, i8) = (2026, 1, 10, 5, 0);

fn six() -> i64 {
    let (y, m, d, h, mi) = JAN10_6;
    utc(y, m, d, h, mi)
}

#[test]
fn a_morning_rule_waters_once() {
    let (s, mut sw, mut auto) = setup();
    let id = s.add_rule(&morning()).unwrap();
    assert!(auto.tick(&mut sw, six() - S).0.is_empty());
    let (c, out) = auto.tick(&mut sw, six());
    assert_eq!(
        c,
        vec![Command {
            device: "valve".into(),
            on: true,
            auto_off_s: Some(630)
        }]
    );
    assert_eq!(out, vec![RuleOut::Fired { rule: id }]);
    assert!(auto.tick(&mut sw, six() + S).0.is_empty());
    water(&mut sw, six());
    assert!(auto.tick(&mut sw, six() + HOUR).0.is_empty(), "once a day");
    let who: Vec<Who> = s
        .switch_history("valve", 0, i64::MAX)
        .unwrap()
        .into_iter()
        .map(|e| e.who)
        .collect();
    assert_eq!(who[0], Who::Rule("Morning watering".into()));
}

#[test]
fn missed_while_off_is_skipped_not_late() {
    let (s, mut sw, mut auto) = setup();
    let id = s.add_rule(&morning()).unwrap();
    let mut st = s.rule_state(id).unwrap();
    st.last_due = Some(six() - 24 * HOUR);
    s.set_rule_state(id, &st).unwrap();
    // the Hub comes back at 6:10
    let (c, out) = auto.tick(&mut sw, six() + 10 * MIN);
    assert!(c.is_empty());
    assert_eq!(
        out,
        vec![RuleOut::Skipped {
            rule: id,
            reason: "missed while the Hub was off".into()
        }]
    );
    assert!(
        auto.tick(&mut sw, six() + 11 * MIN).1.is_empty(),
        "said once"
    );

    // back at 6:01 instead: it still runs, once
    let (s, mut sw, mut auto) = setup();
    let id = s.add_rule(&morning()).unwrap();
    s.set_rule_state(id, &st).unwrap();
    assert!(valve_on(&auto.tick(&mut sw, six() + MIN).0));
    assert!(auto.tick(&mut sw, six() + MIN + S).0.is_empty());
}

#[test]
fn already_on_is_skipped() {
    let (s, mut sw, mut auto) = setup();
    let id = s.add_rule(&morning()).unwrap();
    sw.request("valve", true, Some(30), Who::Key(1), six() - MIN)
        .unwrap();
    sw.device_state("valve", true, six() - MIN + S);
    let (c, out) = auto.tick(&mut sw, six());
    assert!(c.is_empty());
    assert_eq!(
        out,
        vec![RuleOut::Skipped {
            rule: id,
            reason: "already on".into()
        }]
    );
    assert_eq!(
        s.switch_info("valve").unwrap().unwrap().run_ends,
        Some(six() + 29 * MIN),
        "the person's run is untouched"
    );
    let ev = s.rule_events(id, 0, i64::MAX).unwrap();
    assert_eq!(
        ev[0].outcome,
        Outcome::Skipped {
            reason: "already on".into()
        }
    );
}

#[test]
fn a_dry_bed_is_watered_rests_and_stops_after_three() {
    let (s, mut sw, mut auto) = setup();
    let id = s.add_rule(&dry_bed()).unwrap();
    let t = six();
    for (i, at) in [t, t + 6 * HOUR, t + 12 * HOUR].into_iter().enumerate() {
        s.record("soil", ReadingKind::Moisture, 20.0, at - MIN)
            .unwrap();
        let (c, _) = auto.tick(&mut sw, at);
        assert!(valve_on(&c), "firing {}", i + 1);
        water(&mut sw, at);
        // resting: still dry an hour later, but no watering
        s.record("soil", ReadingKind::Moisture, 20.0, at + HOUR)
            .unwrap();
        assert!(auto.tick(&mut sw, at + HOUR).0.is_empty());
    }
    let r = s.rules().unwrap().remove(0);
    assert!(r.paused);
    assert_eq!(
        r.paused_reason.as_deref(),
        Some("Watered 3 times, moisture didn't rise: check the valve or the sensor")
    );
    s.record("soil", ReadingKind::Moisture, 20.0, t + 18 * HOUR)
        .unwrap();
    assert!(auto.tick(&mut sw, t + 18 * HOUR).0.is_empty());
    let _ = id;
}

#[test]
fn a_recovered_reading_resets_the_count() {
    let (s, mut sw, mut auto) = setup();
    let id = s.add_rule(&dry_bed()).unwrap();
    let t = six();
    for at in [t, t + 6 * HOUR] {
        s.record("soil", ReadingKind::Moisture, 20.0, at).unwrap();
        assert!(valve_on(&auto.tick(&mut sw, at).0));
        water(&mut sw, at);
    }
    assert_eq!(s.rule_state(id).unwrap().strikes, 2);
    s.record("soil", ReadingKind::Moisture, 35.0, t + 7 * HOUR)
        .unwrap();
    auto.tick(&mut sw, t + 7 * HOUR);
    assert_eq!(s.rule_state(id).unwrap().strikes, 0);
    s.record("soil", ReadingKind::Moisture, 20.0, t + 13 * HOUR)
        .unwrap();
    assert!(valve_on(&auto.tick(&mut sw, t + 13 * HOUR).0));
    assert!(!s.rules().unwrap()[0].paused);
}

#[test]
fn stale_or_outside_hours_does_not_fire() {
    let (s, mut sw, mut auto) = setup();
    s.add_rule(&dry_bed()).unwrap();
    let t = six();
    s.record("soil", ReadingKind::Moisture, 20.0, t - 3 * HOUR)
        .unwrap();
    assert!(auto.tick(&mut sw, t).0.is_empty(), "stale");

    let (s, mut sw, mut auto) = setup();
    let mut r = dry_bed();
    r.when = When::Sensor {
        device: "soil".into(),
        kind: ReadingKind::Moisture,
        below: true,
        level: 30.0,
        rest_h: 6,
        hours: Some(((5, 0), (9, 0))),
    };
    s.add_rule(&r).unwrap();
    s.record("soil", ReadingKind::Moisture, 20.0, t).unwrap();
    assert!(valve_on(&auto.tick(&mut sw, t).0), "inside its hours");
    water(&mut sw, t);
    // rested by noon, still dry, but outside its hours
    let noon = t + 6 * HOUR;
    s.record("soil", ReadingKind::Moisture, 20.0, noon).unwrap();
    assert!(auto.tick(&mut sw, noon).0.is_empty(), "outside its hours");
}

#[test]
fn pause_all_stops_everything() {
    let (s, mut sw, mut auto) = setup();
    s.add_rule(&morning()).unwrap();
    s.add_rule(&dry_bed()).unwrap();
    s.set_paused_all(true).unwrap();
    s.record("soil", ReadingKind::Moisture, 20.0, six())
        .unwrap();
    assert!(auto.tick(&mut sw, six()).0.is_empty());
    s.set_paused_all(false).unwrap();
    assert!(valve_on(&auto.tick(&mut sw, six() + S).0), "the dry bed");
}

#[test]
fn a_clock_behind_waits() {
    let (s, mut sw, mut auto) = setup();
    s.add_rule(&dry_bed()).unwrap();
    let t = six();
    s.set_last_seen(t).unwrap();
    s.record("soil", ReadingKind::Moisture, 20.0, t - HOUR)
        .unwrap();
    let (c, out) = auto.tick(&mut sw, t - HOUR);
    assert!(c.is_empty());
    assert_eq!(out, vec![RuleOut::Waiting]);
    assert!(auto.tick(&mut sw, t - HOUR + S).1.is_empty(), "said once");
    assert!(auto.waiting());
    s.record("soil", ReadingKind::Moisture, 20.0, t).unwrap();
    assert!(valve_on(&auto.tick(&mut sw, t + S).0));
    assert!(!auto.waiting());
}

#[test]
fn sunset_light_until_eleven() {
    let (s, mut sw, mut auto) = setup();
    let id = s
        .add_rule(&Rule {
            name: "Porch light".into(),
            switch: "light".into(),
            when: When::Sun {
                event: SunEvent::Sunset,
                offset_min: 0,
            },
            action: Action::On {
                until: Some(Until::Time { at: (23, 0) }),
            },
            ..morning()
        })
        .unwrap();
    let noon = utc(2026, 6, 21, 10, 0);
    let sunset = next_due(
        &When::Sun {
            event: SunEvent::Sunset,
            offset_min: 0,
        },
        &place(),
        noon,
    )
    .unwrap();
    assert!(auto.tick(&mut sw, noon).0.is_empty());
    let (c, out) = auto.tick(&mut sw, sunset);
    let eleven = utc(2026, 6, 21, 21, 0);
    // under two hours, so the device's own timer is set too
    assert_eq!(
        c,
        vec![Command {
            device: "light".into(),
            on: true,
            auto_off_s: Some(((eleven - sunset + 999) / 1000) as u32 + 30)
        }]
    );
    assert_eq!(out, vec![RuleOut::Fired { rule: id }]);
    assert_eq!(
        s.switch_info("light").unwrap().unwrap().run_ends,
        Some(utc(2026, 6, 21, 21, 0))
    );
}

#[test]
fn a_rule_with_no_answer_says_so() {
    let (s, mut sw, mut auto) = setup();
    let id = s.add_rule(&morning()).unwrap();
    assert!(valve_on(&auto.tick(&mut sw, six()).0));
    let (_, events) = sw.tick(six() + 10 * S);
    assert!(!events.is_empty(), "the Switcher reports no answer");
    assert_eq!(
        auto.no_answer("valve", six() + 10 * S),
        vec![RuleOut::Skipped {
            rule: id,
            reason: "no answer".into()
        }]
    );
    // a no-answer long after a rule switched isn't the rule's
    assert!(auto.no_answer("valve", six() + HOUR).is_empty());
}

#[test]
fn a_rule_that_cant_switch_says_so_once_per_rest() {
    let (s, mut sw, mut auto) = setup();
    // a light rule kept on "until 23:00"; the switch later becomes a valve
    let id = s
        .add_rule(&Rule {
            name: "Dry lamp".into(),
            switch: "light".into(),
            action: Action::On {
                until: Some(Until::Time { at: (23, 0) }),
            },
            ..dry_bed()
        })
        .unwrap();
    s.set_switch("light", Some(loma_hub::store::SwitchKind::Valve), None)
        .unwrap();
    s.record("soil", ReadingKind::Moisture, 20.0, six())
        .unwrap();
    for t in 0..5 {
        auto.tick(&mut sw, six() + t * S);
    }
    assert_eq!(
        s.rule_events(id, 0, i64::MAX).unwrap().len(),
        1,
        "not every second"
    );
}

#[test]
fn a_sun_end_without_a_place_never_leaves_a_light_on() {
    let (s, mut sw, mut auto) = setup();
    s.set_place(&Place::default()).unwrap();
    // made before the place was cleared (or stored by an older Loma)
    let id = s
        .add_rule(&Rule {
            name: "Evening light".into(),
            switch: "light".into(),
            action: Action::On {
                until: Some(Until::Sun {
                    event: SunEvent::Sunrise,
                    offset_min: 0,
                }),
            },
            ..morning()
        })
        .unwrap();
    // 6:00 UTC now that the place is gone
    let (c, out) = auto.tick(&mut sw, utc(2026, 1, 10, 6, 0));
    assert!(c.is_empty(), "never on without an end");
    assert!(matches!(&out[..], [RuleOut::Skipped { rule, .. }] if *rule == id));
}

#[test]
fn a_hand_run_needs_a_fresh_reading_before_a_sensor_rule_waters() {
    let (s, mut sw, mut auto) = setup();
    s.add_rule(&dry_bed()).unwrap();
    let t = six();
    // the bed was dry, then someone watered it by hand
    s.record("soil", ReadingKind::Moisture, 20.0, t - 5 * MIN)
        .unwrap();
    sw.request("valve", true, Some(10), Who::Key(1), t - 4 * MIN)
        .unwrap();
    sw.device_state("valve", true, t - 4 * MIN + S);
    assert!(auto.tick(&mut sw, t).0.is_empty(), "running");
    sw.tick(t + 6 * MIN);
    sw.device_state("valve", false, t + 6 * MIN + S);
    assert!(
        auto.tick(&mut sw, t + 7 * MIN).0.is_empty(),
        "the dry reading is from before the hand run"
    );
    s.record("soil", ReadingKind::Moisture, 20.0, t + 20 * MIN)
        .unwrap();
    assert!(
        valve_on(&auto.tick(&mut sw, t + 20 * MIN).0),
        "still dry after"
    );
}

#[test]
fn a_valve_that_couldnt_switch_off_isnt_switched_on() {
    let (s, mut sw, mut auto) = setup();
    let id = s.add_rule(&morning()).unwrap();
    sw.request("valve", true, Some(10), Who::Key(1), six() - 30 * MIN)
        .unwrap();
    sw.device_state("valve", true, six() - 30 * MIN + S);
    sw.request("valve", false, None, Who::Key(1), six() - 20 * MIN)
        .unwrap();
    // no answer for ten minutes: "Couldn't switch off"
    for m in (0..=10).map(|m| six() - 20 * MIN + m * MIN) {
        sw.tick(m);
    }
    assert_eq!(
        s.switch_info("valve").unwrap().unwrap().state,
        loma_hub::store::SwitchState::Failed
    );
    let (c, out) = auto.tick(&mut sw, six());
    assert!(!valve_on(&c));
    assert!(matches!(&out[..], [RuleOut::Skipped { rule, .. }] if *rule == id));
}
