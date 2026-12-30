//! Removing a browser or an automation for good: a removed browser hears
//! nothing more, and nothing new ever takes over a removed one's number.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::http::Request;
use http_body_util::BodyExt;
use loma_hub::api::{AppState, router};
use loma_hub::mqtt::LiveEvent;
use loma_hub::rules::{Action, Outcome, Rule, RuleEvent, Until, When};
use loma_hub::store::{ReadingKind, Store, SwitchEvent, Who};
use rusqlite::Connection;
use tower::ServiceExt;

fn pair(s: &Store, label: &str) -> (String, i64) {
    let code = s.new_code(1).unwrap();
    let key = s.pair(&code, label, 1).unwrap().unwrap();
    let id = s.check_key(&key).unwrap().unwrap();
    (key, id)
}

fn rule(name: &str) -> Rule {
    Rule {
        id: 0,
        name: name.into(),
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

fn reading(value: f64) -> LiveEvent {
    LiveEvent::Reading {
        device: "bed".into(),
        kind: ReadingKind::Moisture,
        value,
        at: 1,
    }
}

async fn listen(s: &AppState, key: &str) -> Body {
    let req = Request::get(format!("/api/live?key={key}"))
        .body(Body::empty())
        .unwrap();
    let res = router(s.clone()).oneshot(req).await.unwrap();
    assert_eq!(res.status(), 200);
    res.into_body()
}

/// The next event, or None once the stream has ended.
async fn next(body: &mut Body) -> Option<String> {
    let frame = tokio::time::timeout(Duration::from_secs(2), body.frame())
        .await
        .expect("an event or the end of the stream")?;
    Some(String::from_utf8_lossy(&frame.unwrap().into_data().unwrap()).into_owned())
}

#[tokio::test]
async fn a_removed_browser_that_fell_behind_is_cut_off() {
    let s = AppState::for_tests(Arc::new(Store::memory().unwrap()));
    let (key, id) = pair(&s.store, "Old phone");
    let mut body = listen(&s, &key).await;
    s.store.remove_key(id).unwrap();
    s.live.send(LiveEvent::KeysChanged);
    // so many events that the news of the removal is dropped for this stream
    for i in 0..300 {
        s.live.send(reading(i as f64));
    }
    assert_eq!(next(&mut body).await, None);
}

#[tokio::test]
async fn a_paired_browser_that_fell_behind_keeps_listening() {
    let s = AppState::for_tests(Arc::new(Store::memory().unwrap()));
    let (key, _) = pair(&s.store, "Phone");
    let mut body = listen(&s, &key).await;
    for i in 0..300 {
        s.live.send(reading(i as f64));
    }
    assert!(next(&mut body).await.unwrap().contains("event: reading"));
}

#[tokio::test]
async fn a_new_pairing_does_not_keep_a_removed_browser_listening() {
    let s = AppState::for_tests(Arc::new(Store::memory().unwrap()));
    let (key, id) = pair(&s.store, "Old phone");
    let mut body = listen(&s, &key).await;
    s.store.remove_key(id).unwrap();
    s.live.send(LiveEvent::KeysChanged);
    pair(&s.store, "New phone");
    s.live.send(reading(7.0));
    assert_eq!(next(&mut body).await, None);
}

#[test]
fn a_new_pairing_never_gets_a_removed_ones_number() {
    let s = Store::memory().unwrap();
    let (_, old) = pair(&s, "Kitchen");
    s.remove_key(old).unwrap();
    let (_, new) = pair(&s, "Office");
    assert!(new > old, "{new} after {old}");
}

#[test]
fn a_new_automation_starts_without_a_removed_ones_history() {
    let s = Store::memory().unwrap();
    let old = s.add_rule(&rule("Old")).unwrap();
    s.log_rule(&RuleEvent {
        rule: old,
        at: 5,
        outcome: Outcome::Switched,
    })
    .unwrap();
    s.remove_rule(old).unwrap();
    let new = s.add_rule(&rule("New")).unwrap();
    assert!(new > old, "{new} after {old}");
    assert!(s.rule_events(new, 0, 100).unwrap().is_empty());
}

/// The tables as Hub 0.3.0 and older made them.
const OLD_TABLES: &str = "
CREATE TABLE rules (
    id INTEGER PRIMARY KEY, body TEXT NOT NULL, paused INTEGER NOT NULL DEFAULT 0,
    paused_reason TEXT);
CREATE TABLE keys (
    id INTEGER PRIMARY KEY, hash BLOB NOT NULL UNIQUE, label TEXT NOT NULL, created INTEGER NOT NULL);
";

/// A file in a folder of its own, gone when dropped.
struct Data(PathBuf);

impl Data {
    fn new(name: &str) -> Data {
        let dir = std::env::temp_dir().join(format!("loma-hub-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Data(dir)
    }
    fn file(&self) -> PathBuf {
        self.0.join("hub.sqlite")
    }
}

impl Drop for Data {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn an_older_hubs_pairings_and_automations_are_kept_and_their_numbers_retired() {
    let data = Data::new("older");
    let made_with = Store::memory().unwrap();
    let (key, _) = pair(&made_with, "unused");
    drop(made_with);
    {
        let c = Connection::open(data.file()).unwrap();
        c.execute_batch(OLD_TABLES).unwrap();
        c.execute(
            "INSERT INTO keys (id, hash, label, created) VALUES (2, ?1, 'Phone', 7)",
            [loma_hub::pairing::key_hash(&key)],
        )
        .unwrap();
        let body = serde_json::to_string(&rule("Morning")).unwrap();
        c.execute(
            "INSERT INTO rules (id, body, paused, paused_reason) VALUES (3, ?1, 1, 'dry')",
            [body],
        )
        .unwrap();
    }
    {
        // history of a removed browser (9) and a removed automation (8)
        let s = Store::open(&data.file()).unwrap();
        s.log_switch(
            "valve",
            SwitchEvent {
                at: 5,
                on: true,
                who: Who::Key(9),
            },
        )
        .unwrap();
        s.log_rule(&RuleEvent {
            rule: 8,
            at: 5,
            outcome: Outcome::Switched,
        })
        .unwrap();
    }
    // back to the old tables, as if that history was already there
    {
        let c = Connection::open(data.file()).unwrap();
        c.execute_batch("ALTER TABLE rules RENAME TO r; ALTER TABLE keys RENAME TO k;")
            .unwrap();
        c.execute_batch(OLD_TABLES).unwrap();
        c.execute_batch(
            "INSERT INTO rules SELECT * FROM r; INSERT INTO keys SELECT * FROM k;
             DROP TABLE r; DROP TABLE k;",
        )
        .unwrap();
    }

    let s = Store::open(&data.file()).unwrap();
    assert_eq!(s.check_key(&key).unwrap(), Some(2), "still paired");
    assert_eq!(s.keys().unwrap(), vec![(2, "Phone".to_string(), 7)]);
    let rules = s.rules().unwrap();
    assert_eq!(rules.len(), 1);
    assert_eq!((rules[0].id, rules[0].name.as_str()), (3, "Morning"));
    assert!(rules[0].paused);
    assert_eq!(rules[0].paused_reason.as_deref(), Some("dry"));
    assert_eq!(pair(&s, "Tablet").1, 10, "past the removed browser's 9");
    assert_eq!(
        s.add_rule(&rule("Evening")).unwrap(),
        9,
        "past the removed automation's 8"
    );
}

#[test]
fn numbers_stay_retired_after_a_restart() {
    let data = Data::new("restart");
    let (key, rule_id) = {
        let s = Store::open(&data.file()).unwrap();
        let (_, id) = pair(&s, "Phone");
        s.remove_key(id).unwrap();
        let r = s.add_rule(&rule("Old")).unwrap();
        s.remove_rule(r).unwrap();
        (id, r)
    };
    let s = Store::open(&data.file()).unwrap();
    assert!(pair(&s, "Tablet").1 > key);
    assert!(s.add_rule(&rule("New")).unwrap() > rule_id);
}
