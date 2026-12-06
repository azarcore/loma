//! Loma's API for automations and the garden's place. Every call needs a
//! paired key; every change tells open Lomas to refresh.

use std::collections::HashMap;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::json;

use crate::api::{AppState, db_error, error, key_id, unauthorized};
use crate::mqtt::LiveEvent;
use crate::rules::{Place, Rule, RuleState, validate};
use crate::schedule::next_due;
use crate::store::StoreError;

/// The body, read only after the key is checked (so a stranger learns
/// nothing from a malformed request).
fn body<T: serde::de::DeserializeOwned>(b: &[u8]) -> Option<T> {
    serde_json::from_slice(b).ok()
}

fn unreadable() -> Response {
    error(StatusCode::BAD_REQUEST, "the Hub couldn't read that")
}

macro_rules! paired {
    ($s:expr, $h:expr) => {
        if key_id(&$s, &$h, None).is_none() {
            return unauthorized();
        }
    };
}

pub async fn list(State(s): State<AppState>, headers: HeaderMap) -> Response {
    paired!(s, headers);
    let now = s.now();
    let place = s.store.place().unwrap_or_default();
    let rules = match s.store.rules() {
        Ok(r) => r,
        Err(e) => return db_error(e),
    };
    let rows: Vec<_> = rules
        .into_iter()
        .map(|r| {
            let next = next_due(&r.when, &place, now);
            let last = s
                .store
                .rule_events(r.id, 0, now)
                .ok()
                .and_then(|mut e| e.pop());
            let mut v = serde_json::to_value(&r).unwrap_or_default();
            v["next"] = json!(next);
            v["last"] = json!(last);
            v
        })
        .collect();
    let waiting = s
        .automator
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .waiting();
    Json(json!({
        "rules": rows,
        "paused_all": s.store.paused_all().unwrap_or(false),
        "place": place,
        "clock_ok": !waiting,
    }))
    .into_response()
}

fn changed(s: &AppState, id: i64) {
    s.automator
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .changed(id, s.now());
    s.live.send(LiveEvent::RulesChanged);
}

pub async fn create(
    State(s): State<AppState>,
    headers: HeaderMap,
    raw: axum::body::Bytes,
) -> Response {
    paired!(s, headers);
    let Some(mut rule) = body::<Rule>(&raw) else {
        return unreadable();
    };
    rule.id = 0;
    rule.name = rule.name.trim().to_string();
    if let Err(msg) = validate(&rule, &s.store) {
        return error(StatusCode::BAD_REQUEST, &msg);
    }
    match s.store.add_rule(&rule) {
        Ok(id) => {
            changed(&s, id);
            (StatusCode::CREATED, Json(json!({ "id": id }))).into_response()
        }
        Err(e) => db_error(e),
    }
}

pub async fn update(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    raw: axum::body::Bytes,
) -> Response {
    paired!(s, headers);
    let Some(mut rule) = body::<Rule>(&raw) else {
        return unreadable();
    };
    let Some(stored) = s
        .store
        .rules()
        .unwrap_or_default()
        .into_iter()
        .find(|r| r.id == id)
    else {
        return error(StatusCode::NOT_FOUND, "no such automation");
    };
    rule.id = id;
    // only Resume resumes: a rule the Hub paused stays paused when edited
    rule.paused = stored.paused;
    rule.paused_reason = stored.paused_reason;
    rule.name = rule.name.trim().to_string();
    if let Err(msg) = validate(&rule, &s.store) {
        return error(StatusCode::BAD_REQUEST, &msg);
    }
    match s.store.update_rule(&rule) {
        Ok(()) => {
            changed(&s, id);
            StatusCode::NO_CONTENT.into_response()
        }
        Err(e) => db_error(e),
    }
}

pub async fn remove(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    paired!(s, headers);
    match s.store.remove_rule(id) {
        Ok(()) => {
            s.live.send(LiveEvent::RulesChanged);
            StatusCode::NO_CONTENT.into_response()
        }
        Err(e) => db_error(e),
    }
}

#[derive(Deserialize)]
pub struct PauseBody {
    paused: bool,
}

/// Pause or resume one rule; resuming forgets its strikes and reason.
pub async fn pause(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    raw: axum::body::Bytes,
) -> Response {
    paired!(s, headers);
    let Some(b) = body::<PauseBody>(&raw) else {
        return unreadable();
    };
    if let Err(e) = s.store.set_paused(id, b.paused, None) {
        return db_error(e);
    }
    if !b.paused {
        let st = s.store.rule_state(id).unwrap_or_default();
        let _ = s.store.set_rule_state(id, &RuleState { strikes: 0, ..st });
    }
    s.live.send(LiveEvent::RulesChanged);
    StatusCode::NO_CONTENT.into_response()
}

pub async fn pause_all(
    State(s): State<AppState>,
    headers: HeaderMap,
    raw: axum::body::Bytes,
) -> Response {
    paired!(s, headers);
    let Some(b) = body::<PauseBody>(&raw) else {
        return unreadable();
    };
    if let Err(e) = s.store.set_paused_all(b.paused) {
        return db_error(e);
    }
    s.live.send(LiveEvent::RulesChanged);
    StatusCode::NO_CONTENT.into_response()
}

pub async fn events(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    paired!(s, headers);
    let num = |k: &str, d: i64| q.get(k).and_then(|v| v.parse().ok()).unwrap_or(d);
    match s.store.rule_events(id, num("from", 0), num("to", i64::MAX)) {
        Ok(e) => Json(e).into_response(),
        Err(e) => db_error(e),
    }
}

pub async fn set_place(
    State(s): State<AppState>,
    headers: HeaderMap,
    raw: axum::body::Bytes,
) -> Response {
    paired!(s, headers);
    let Some(p) = body::<Place>(&raw) else {
        return unreadable();
    };
    match s.store.set_place(&p) {
        Ok(()) => {
            // times move with the zone: count every rule's moments from now,
            // so none runs twice today or is called missed
            let now = s.now();
            let auto = s.automator.lock().unwrap_or_else(|e| e.into_inner());
            for r in s.store.rules().unwrap_or_default() {
                auto.changed(r.id, now);
            }
            drop(auto);
            s.live.send(LiveEvent::RulesChanged);
            StatusCode::NO_CONTENT.into_response()
        }
        Err(StoreError::Invalid(msg)) => error(StatusCode::BAD_REQUEST, &msg),
        Err(e) => db_error(e),
    }
}
