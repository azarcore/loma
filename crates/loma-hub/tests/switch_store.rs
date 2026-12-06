//! The Hub's store for switches: kinds, state, runs, history, power.

use loma_hub::store::{
    Announce, ReadingKind, Store, SwitchEvent, SwitchKind, SwitchState, Who, guess_kind,
};

const DAY: i64 = 86_400_000;

fn ann(name: &str, model: &str, switch: bool, kind: Option<SwitchKind>) -> Announce {
    Announce {
        name: name.into(),
        model: model.into(),
        brand: "test".into(),
        readings: vec![],
        switch,
        kind,
    }
}

#[test]
fn kinds_are_guessed_from_words_unless_given() {
    assert_eq!(
        guess_kind(&ann("Bed valve", "", true, None)),
        SwitchKind::Valve
    );
    assert_eq!(
        guess_kind(&ann("Front lawn", "Irrigation relay", true, None)),
        SwitchKind::Valve
    );
    assert_eq!(
        guess_kind(&ann("Kettle", "Smart Plug S", true, None)),
        SwitchKind::Plug
    );
    assert_eq!(
        guess_kind(&ann("Porch lamp", "", true, None)),
        SwitchKind::Light
    );
    assert_eq!(
        guess_kind(&ann("Relay 1", "", true, None)),
        SwitchKind::Other
    );
    assert_eq!(
        guess_kind(&ann("Relay 1", "", true, Some(SwitchKind::Light))),
        SwitchKind::Light
    );
}

#[test]
fn a_switch_is_announced_and_the_persons_choices_stick() {
    let s = Store::memory().unwrap();
    s.announce("demo-valve", ann("Bed valve", "", true, None), 1)
        .unwrap();
    s.announce("demo-bed", ann("Bed sensor", "", false, None), 1)
        .unwrap();
    let d = s.devices().unwrap();
    let valve = d.iter().find(|d| d.id == "demo-valve").unwrap();
    let sw = valve.switch.as_ref().expect("a switch");
    assert_eq!(
        (sw.kind, sw.state, sw.minutes, sw.run_ends),
        (SwitchKind::Valve, SwitchState::Unknown, 10, None)
    );
    assert!(
        d.iter()
            .find(|d| d.id == "demo-bed")
            .unwrap()
            .switch
            .is_none()
    );
    s.set_switch("demo-valve", Some(SwitchKind::Plug), Some(15))
        .unwrap();
    s.announce("demo-valve", ann("Bed valve", "", true, None), 2)
        .unwrap();
    let sw = s
        .devices()
        .unwrap()
        .into_iter()
        .find(|d| d.id == "demo-valve")
        .unwrap()
        .switch
        .unwrap();
    assert_eq!((sw.kind, sw.minutes), (SwitchKind::Plug, 15));
    assert!(
        s.set_switch("demo-bed", Some(SwitchKind::Plug), None)
            .is_err(),
        "not a switch"
    );
}

#[test]
fn power_is_a_reading() {
    let s = Store::memory().unwrap();
    s.record("plug", ReadingKind::Power, 34.4, 5).unwrap();
    assert_eq!(
        s.history("plug", ReadingKind::Power, 0, 10).unwrap(),
        vec![(5, 34.4)]
    );
    assert_eq!(ReadingKind::parse("power"), Some(ReadingKind::Power));
}

#[test]
fn state_runs_and_history_survive_a_restart() {
    let dir = std::env::temp_dir().join(format!("loma-hub-sw-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("hub.sqlite");
    let _ = std::fs::remove_file(&path);
    {
        let s = Store::open(&path).unwrap();
        s.announce("demo-valve", ann("Bed valve", "", true, None), 1)
            .unwrap();
        let code = s.new_code(0).unwrap();
        let key = s.pair(&code, "Loma on iPhone", 1).unwrap().unwrap();
        let kid = s.check_key(&key).unwrap().unwrap();
        s.switch_state("demo-valve", SwitchState::On, 100).unwrap();
        s.set_run("demo-valve", Some(700)).unwrap();
        s.log_switch(
            "demo-valve",
            SwitchEvent {
                at: 100,
                on: true,
                who: Who::Key(kid),
            },
        )
        .unwrap();
        s.log_switch(
            "demo-valve",
            SwitchEvent {
                at: 700,
                on: false,
                who: Who::Timer,
            },
        )
        .unwrap();
    }
    let s = Store::open(&path).unwrap();
    let sw = s.devices().unwrap()[0].switch.clone().unwrap();
    assert_eq!(
        (sw.state, sw.run_ends, sw.changed),
        (SwitchState::On, Some(700), Some(100))
    );
    assert_eq!(s.runs().unwrap(), vec![("demo-valve".to_string(), 700)]);
    let h = s.switch_history("demo-valve", 0, 1000).unwrap();
    assert_eq!(h.len(), 2);
    assert!(matches!(h[0].who, Who::Key(_)) && h[1].who == Who::Timer && !h[1].on);
    let kid = match h[0].who {
        Who::Key(k) => k,
        _ => unreachable!(),
    };
    assert_eq!(s.key_label(kid).unwrap().as_deref(), Some("Loma on iPhone"));
    s.remove_key(kid).unwrap();
    assert_eq!(s.key_label(kid).unwrap(), None);
    s.set_run("demo-valve", None).unwrap();
    assert!(s.runs().unwrap().is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn old_switch_history_is_pruned() {
    let s = Store::memory().unwrap();
    let now = 400 * DAY;
    s.log_switch(
        "v",
        SwitchEvent {
            at: now - 366 * DAY,
            on: true,
            who: Who::Device,
        },
    )
    .unwrap();
    s.log_switch(
        "v",
        SwitchEvent {
            at: now - 10 * DAY,
            on: false,
            who: Who::Restart,
        },
    )
    .unwrap();
    s.prune(now).unwrap();
    let h = s.switch_history("v", 0, now).unwrap();
    assert_eq!(h.len(), 1);
    assert_eq!(h[0].who, Who::Restart);
}
