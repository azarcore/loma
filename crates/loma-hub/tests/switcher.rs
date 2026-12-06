//! The Switcher: requests, device states, timers, retries, restarts.

use std::sync::Arc;

use loma_hub::store::{Announce, Store, SwitchKind, SwitchState, Who};
use loma_hub::switcher::{Command, SwitchError, SwitchEventOut, Switcher};

const S: i64 = 1000;
const MIN: i64 = 60 * S;

fn setup() -> (Arc<Store>, Switcher) {
    let store = Arc::new(Store::memory().unwrap());
    let a = |name: &str| Announce {
        name: name.into(),
        model: String::new(),
        brand: "demo".into(),
        readings: vec![],
        switch: true,
        kind: None,
    };
    store.announce("valve", a("Bed valve"), 0).unwrap();
    store.announce("plug", a("Kettle plug"), 0).unwrap();
    store
        .announce(
            "sensor",
            Announce {
                switch: false,
                ..a("Bed sensor")
            },
            0,
        )
        .unwrap();
    let sw = Switcher::new(store.clone());
    (store, sw)
}

fn cmd(device: &str, on: bool, auto_off_s: Option<u32>) -> Command {
    Command {
        device: device.into(),
        on,
        auto_off_s,
    }
}

fn state(store: &Store, id: &str) -> (SwitchState, Option<i64>) {
    let i = store.switch_info(id).unwrap().unwrap();
    (i.state, i.run_ends)
}

fn whos(store: &Store, id: &str) -> Vec<(bool, Who)> {
    store
        .switch_history(id, 0, i64::MAX)
        .unwrap()
        .into_iter()
        .map(|e| (e.on, e.who))
        .collect()
}

#[test]
fn a_valve_run_ends_on_time() {
    let (store, mut sw) = setup();
    let c = sw.request("valve", true, Some(10), Who::Key(1), 0).unwrap();
    assert_eq!(c, vec![cmd("valve", true, Some(630))]);
    assert_eq!(state(&store, "valve").1, Some(10 * MIN));
    let (c, ev) = sw.device_state("valve", true, S);
    assert!(c.is_empty());
    assert!(ev.iter().any(|e| matches!(
        e,
        SwitchEventOut::State {
            state: SwitchState::On,
            ..
        }
    )));
    // nothing at 9 minutes; off at 10
    assert!(sw.tick(9 * MIN).0.is_empty());
    let (c, _) = sw.tick(10 * MIN);
    assert_eq!(c, vec![cmd("valve", false, None)]);
    sw.device_state("valve", false, 10 * MIN + S);
    assert_eq!(state(&store, "valve"), (SwitchState::Off, None));
    assert_eq!(
        whos(&store, "valve"),
        vec![(true, Who::Key(1)), (false, Who::Timer)]
    );
}

#[test]
fn valves_use_their_default_and_refuse_bad_minutes() {
    let (store, mut sw) = setup();
    store.set_switch("valve", None, Some(15)).unwrap();
    assert_eq!(
        sw.request("valve", true, None, Who::Key(1), 0).unwrap(),
        vec![cmd("valve", true, Some(930))]
    );
    assert_eq!(
        sw.request("valve", true, Some(0), Who::Key(1), 0),
        Err(SwitchError::BadMinutes)
    );
    assert_eq!(
        sw.request("valve", true, Some(121), Who::Key(1), 0),
        Err(SwitchError::BadMinutes)
    );
    assert_eq!(
        sw.request("sensor", true, None, Who::Key(1), 0),
        Err(SwitchError::NotASwitch)
    );
    assert_eq!(
        sw.request("nope", true, None, Who::Key(1), 0),
        Err(SwitchError::NotASwitch)
    );
}

#[test]
fn plugs_stay_on_unless_given_a_time() {
    let (store, mut sw) = setup();
    assert_eq!(
        sw.request("plug", true, None, Who::Key(1), 0).unwrap(),
        vec![cmd("plug", true, None)]
    );
    assert_eq!(state(&store, "plug").1, None);
    assert_eq!(
        sw.request("plug", true, Some(5), Who::Key(1), 0).unwrap(),
        vec![cmd("plug", true, Some(330))]
    );
    assert_eq!(state(&store, "plug").1, Some(5 * MIN));
}

#[test]
fn no_answer_is_reported_once_and_a_late_answer_still_counts() {
    let (store, mut sw) = setup();
    sw.request("plug", true, None, Who::Key(1), 0).unwrap();
    assert!(sw.tick(9 * S).1.is_empty());
    let (_, ev) = sw.tick(10 * S);
    assert_eq!(
        ev,
        vec![SwitchEventOut::NoAnswer {
            device: "plug".into()
        }]
    );
    assert!(sw.tick(20 * S).1.is_empty(), "only once");
    assert_eq!(state(&store, "plug").0, SwitchState::Unknown);
    sw.device_state("plug", true, 30 * S);
    assert_eq!(state(&store, "plug").0, SwitchState::On);
    assert_eq!(whos(&store, "plug"), vec![(true, Who::Key(1))]);
}

#[test]
fn an_unanswered_off_is_retried_then_marked_failed() {
    let (store, mut sw) = setup();
    sw.request("valve", true, Some(5), Who::Key(1), 0).unwrap();
    sw.device_state("valve", true, S);
    assert_eq!(
        sw.request("valve", false, None, Who::Key(1), MIN).unwrap(),
        vec![cmd("valve", false, None)]
    );
    assert_eq!(state(&store, "valve").1, None, "the run is over");
    assert!(sw.tick(MIN + 29 * S).0.is_empty());
    assert_eq!(sw.tick(MIN + 30 * S).0, vec![cmd("valve", false, None)]);
    let mut t = MIN + 30 * S;
    while t < MIN + 10 * MIN - 30 * S {
        t += 30 * S;
        sw.tick(t);
    }
    assert_ne!(state(&store, "valve").0, SwitchState::Failed);
    let (c, ev) = sw.tick(MIN + 10 * MIN + S);
    assert_eq!(c, vec![cmd("valve", false, None)]);
    assert!(ev.iter().any(|e| matches!(
        e,
        SwitchEventOut::State {
            state: SwitchState::Failed,
            ..
        }
    )));
    assert_eq!(state(&store, "valve").0, SwitchState::Failed);
    // then every 5 minutes
    let after = MIN + 10 * MIN + S;
    assert!(sw.tick(after + 4 * MIN).0.is_empty());
    assert_eq!(sw.tick(after + 5 * MIN).0, vec![cmd("valve", false, None)]);
    // the device answers at last
    sw.device_state("valve", false, after + 6 * MIN);
    assert_eq!(state(&store, "valve").0, SwitchState::Off);
    assert!(sw.tick(after + 20 * MIN).0.is_empty(), "no more retries");
}

#[test]
fn a_valve_opened_at_the_device_gets_a_run() {
    let (store, mut sw) = setup();
    store.set_switch("valve", None, Some(15)).unwrap();
    let (c, _) = sw.device_state("valve", true, 0);
    assert_eq!(
        c,
        vec![cmd("valve", true, Some(930))],
        "the device's own safety timer too"
    );
    assert_eq!(state(&store, "valve"), (SwitchState::On, Some(15 * MIN)));
    assert_eq!(whos(&store, "valve"), vec![(true, Who::Device)]);
    // a plug switched at the device is only logged
    let (c, _) = sw.device_state("plug", true, 0);
    assert!(c.is_empty());
    assert_eq!(state(&store, "plug"), (SwitchState::On, None));
}

#[test]
fn the_last_request_wins_and_late_answers_dont_restart_runs() {
    let (store, mut sw) = setup();
    sw.request("valve", true, Some(10), Who::Key(1), 0).unwrap();
    sw.request("valve", false, None, Who::Key(2), S).unwrap();
    // the device's late answer to the first request
    let (c, _) = sw.device_state("valve", true, 2 * S);
    assert!(c.is_empty(), "no new run");
    assert_eq!(state(&store, "valve").1, None);
    // then it answers the off
    sw.device_state("valve", false, 3 * S);
    assert_eq!(state(&store, "valve"), (SwitchState::Off, None));
    assert!(sw.tick(20 * MIN).0.is_empty(), "no timer left behind");
}

#[test]
fn a_restart_resumes_runs_and_closes_open_valves() {
    let (store, mut sw) = setup();
    sw.request("valve", true, Some(10), Who::Key(1), 0).unwrap();
    sw.device_state("valve", true, S);
    // the Hub restarts 3 minutes in
    let mut sw = Switcher::new(store.clone());
    let (c, _) = sw.restart(3 * MIN);
    assert!(c.is_empty(), "the run goes on");
    assert_eq!(state(&store, "valve").1, Some(10 * MIN));
    assert_eq!(sw.tick(10 * MIN).0, vec![cmd("valve", false, None)]);

    // a valve on with no run (or past its end) is closed
    let (store, _) = setup();
    store.switch_state("valve", SwitchState::On, 0).unwrap();
    let mut sw = Switcher::new(store.clone());
    let (c, _) = sw.restart(MIN);
    assert_eq!(c, vec![cmd("valve", false, None)]);
    sw.device_state("valve", false, MIN + S);
    assert_eq!(whos(&store, "valve"), vec![(false, Who::Restart)]);
}

#[test]
fn changing_a_valve_to_a_plug_keeps_its_run() {
    let (store, mut sw) = setup();
    sw.request("valve", true, Some(10), Who::Key(1), 0).unwrap();
    sw.device_state("valve", true, S);
    store
        .set_switch("valve", Some(SwitchKind::Plug), None)
        .unwrap();
    assert_eq!(sw.tick(10 * MIN).0, vec![cmd("valve", false, None)]);
}

#[test]
fn an_off_answered_before_a_newer_on_keeps_the_run() {
    let (store, mut sw) = setup();
    sw.request("valve", false, None, Who::Key(1), 0).unwrap();
    sw.request("valve", true, Some(10), Who::Key(2), S).unwrap();
    // the device answers the off, then the on
    sw.device_state("valve", false, 2 * S);
    assert_eq!(state(&store, "valve").1, Some(S + 10 * MIN), "run kept");
    sw.device_state("valve", true, 3 * S);
    assert_eq!(
        state(&store, "valve"),
        (SwitchState::On, Some(S + 10 * MIN))
    );
    assert_eq!(sw.tick(S + 10 * MIN).0, vec![cmd("valve", false, None)]);
}

#[test]
fn a_stale_off_report_keeps_a_requested_run() {
    let (store, mut sw) = setup();
    sw.request("valve", true, Some(10), Who::Key(1), 0).unwrap();
    sw.device_state("valve", false, S);
    assert_eq!(state(&store, "valve").1, Some(10 * MIN), "run kept");
    sw.device_state("valve", true, 2 * S);
    assert_eq!(sw.tick(10 * MIN).0, vec![cmd("valve", false, None)]);
}

#[test]
fn a_plug_made_a_valve_while_on_gets_a_run() {
    let (store, mut sw) = setup();
    sw.request("plug", true, None, Who::Key(1), 0).unwrap();
    sw.device_state("plug", true, S);
    store
        .set_switch("plug", Some(SwitchKind::Valve), None)
        .unwrap();
    let (c, _) = sw.tick(2 * S);
    assert_eq!(c, vec![cmd("plug", true, Some(10 * 60 + 30))]);
    assert_eq!(state(&store, "plug").1, Some(2 * S + 10 * MIN));
    assert!(sw.tick(3 * S).0.is_empty(), "started once");
    assert_eq!(sw.tick(2 * S + 10 * MIN).0, vec![cmd("plug", false, None)]);
}

const HOUR: i64 = 60 * MIN;

#[test]
fn a_rule_runs_a_light_to_an_end_time() {
    let (store, mut sw) = setup();
    let rule = Who::Rule("Porch light".into());
    let c = sw
        .request_until("plug", true, Some(5 * HOUR), rule.clone(), 0)
        .unwrap();
    assert_eq!(
        c,
        vec![cmd("plug", true, None)],
        "no device timer for a plug"
    );
    sw.device_state("plug", true, S);
    assert!(sw.tick(5 * HOUR - S).0.is_empty());
    assert_eq!(sw.tick(5 * HOUR).0, vec![cmd("plug", false, None)]);
    sw.device_state("plug", false, 5 * HOUR + S);
    assert_eq!(
        whos(&store, "plug"),
        vec![(true, rule), (false, Who::Timer)]
    );
}

#[test]
fn a_persons_off_and_on_clears_the_rules_end() {
    let (_, mut sw) = setup();
    sw.request_until(
        "plug",
        true,
        Some(5 * HOUR),
        Who::Rule("Porch light".into()),
        0,
    )
    .unwrap();
    sw.device_state("plug", true, S);
    sw.request("plug", false, None, Who::Key(1), HOUR).unwrap();
    sw.device_state("plug", false, HOUR + S);
    sw.request("plug", true, None, Who::Key(1), 2 * HOUR)
        .unwrap();
    sw.device_state("plug", true, 2 * HOUR + S);
    assert!(sw.tick(5 * HOUR).0.is_empty(), "the person's now");
}

#[test]
fn rule_runs_are_capped() {
    let (_, mut sw) = setup();
    let r = || Who::Rule("r".into());
    assert_eq!(
        sw.request_until("valve", true, Some(121 * MIN), r(), 0),
        Err(SwitchError::BadMinutes)
    );
    assert_eq!(
        sw.request_until("plug", true, Some(25 * HOUR), r(), 0),
        Err(SwitchError::BadMinutes)
    );
    assert_eq!(
        sw.request_until("valve", true, Some(30 * MIN), r(), 0),
        Ok(vec![cmd("valve", true, Some(30 * 60 + 30))])
    );
}

#[test]
fn is_on_counts_pending() {
    let (_, mut sw) = setup();
    assert!(!sw.is_on("valve"));
    sw.request("valve", true, Some(10), Who::Key(1), 0).unwrap();
    assert!(sw.is_on("valve"), "asked for");
    sw.device_state("valve", true, S);
    assert!(sw.is_on("valve"));
    sw.request("valve", false, None, Who::Key(1), 2 * S)
        .unwrap();
    assert!(!sw.is_on("valve"), "an off asked for");
}
