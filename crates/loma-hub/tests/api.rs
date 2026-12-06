//! The Hub's MQTT handling, API and page.

use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use loma_hub::api::{AppState, router};
use loma_hub::mqtt::{Live, handle_message};
use loma_hub::store::Store;
use tower::ServiceExt;

fn state() -> AppState {
    AppState::for_tests(Arc::new(Store::memory().unwrap()))
}

async fn send(s: &AppState, req: Request<Body>) -> (StatusCode, String, axum::http::HeaderMap) {
    let res = router(s.clone()).oneshot(req).await.unwrap();
    let status = res.status();
    let headers = res.headers().clone();
    let body = res.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8_lossy(&body).into_owned(), headers)
}

fn get(path: &str, key: Option<&str>) -> Request<Body> {
    let mut r = Request::get(path);
    if let Some(k) = key {
        r = r.header(header::AUTHORIZATION, format!("Bearer {k}"));
    }
    r.body(Body::empty()).unwrap()
}

async fn paired(s: &AppState) -> String {
    let code = s.store.new_code(s.now()).unwrap();
    let req = Request::post("/api/pair")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(format!(r#"{{"code":"{code}","label":"Test"}}"#)))
        .unwrap();
    let (status, body, _) = send(s, req).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let v: serde_json::Value = serde_json::from_str(&body).unwrap();
    v["key"].as_str().unwrap().to_string()
}

#[tokio::test]
async fn info_needs_no_key_but_devices_do() {
    let s = state();
    let (status, body, _) = send(&s, get("/api/info", None)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("Loma Hub"));
    assert_eq!(
        send(&s, get("/api/devices", None)).await.0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        send(&s, get("/api/devices", Some("wrong"))).await.0,
        StatusCode::UNAUTHORIZED
    );
    let key = paired(&s).await;
    assert_eq!(
        send(&s, get("/api/devices", Some(&key))).await.0,
        StatusCode::OK
    );
}

#[tokio::test]
async fn wrong_codes_are_refused_then_slowed() {
    let s = state();
    s.store.new_code(s.now()).unwrap();
    let pair = |code: &str| {
        Request::post("/api/pair")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(format!(r#"{{"code":"{code}","label":"x"}}"#)))
            .unwrap()
    };
    for _ in 0..5 {
        assert_eq!(send(&s, pair("1234567")).await.0, StatusCode::FORBIDDEN);
    }
    assert_eq!(
        send(&s, pair("1234567")).await.0,
        StatusCode::TOO_MANY_REQUESTS
    );
}

#[tokio::test]
async fn readings_from_mqtt_reach_devices_history_and_the_live_stream() {
    let s = state();
    let key = paired(&s).await;
    // a reading before its announce is kept
    handle_message(
        &s.store,
        &s.live,
        "loma/reading/demo-bed/moisture",
        br#"{"value":31,"at":1000}"#,
        5,
    );
    handle_message(
        &s.store,
        &s.live,
        "loma/announce/demo-bed",
        br#"{"name":"Bed","model":"Demo","brand":"demo","readings":["moisture"]}"#,
        5,
    );
    // junk is ignored
    handle_message(
        &s.store,
        &s.live,
        "loma/reading/demo-bed/moisture",
        b"not json",
        5,
    );
    handle_message(
        &s.store,
        &s.live,
        "loma/reading/demo-bed/wetness",
        br#"{"value":1}"#,
        5,
    );
    handle_message(
        &s.store,
        &s.live,
        "loma/reading/../moisture",
        br#"{"value":1}"#,
        5,
    );
    let (_, body, _) = send(&s, get("/api/devices", Some(&key))).await;
    let v: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(v.as_array().unwrap().len(), 1, "{body}");
    assert_eq!(v[0]["id"], "demo-bed");
    assert_eq!(v[0]["last"][0][1], 31.0);
    let (status, body, _) = send(
        &s,
        get(
            "/api/devices/demo-bed/history?kind=moisture&from=0&to=2000",
            Some(&key),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, "[[1000,31.0]]");
    assert_eq!(
        send(
            &s,
            get(
                "/api/devices/demo-bed/history?kind=wetness&from=0&to=2",
                Some(&key)
            )
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );

    // the live stream: key in the query, a reading arrives
    let res = router(s.clone())
        .oneshot(get(&format!("/api/live?key={key}"), None))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let mut body = res.into_body();
    let live = s.live.clone();
    let store = s.store.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(50)).await;
        handle_message(
            &store,
            &live,
            "loma/reading/demo-bed/moisture",
            br#"{"value":33.5,"at":2000}"#,
            6,
        );
    });
    let mut seen = String::new();
    while !seen.contains("33.5") {
        let frame = tokio::time::timeout(Duration::from_secs(2), body.frame())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        if let Ok(d) = frame.into_data() {
            seen.push_str(&String::from_utf8_lossy(&d));
        }
    }
    assert!(seen.contains("event: reading"), "{seen}");

    // removing the key ends the stream
    let id = s.store.keys().unwrap()[0].0;
    let req = Request::post(format!("/keys/{id}/remove"))
        .body(Body::empty())
        .unwrap();
    let (status, _, _) = send(&s, req).await;
    assert!(status.is_redirection() || status.is_success(), "{status}");
    let ended = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            match body.frame().await {
                None => break,
                Some(Err(_)) => break,
                Some(Ok(_)) => {}
            }
        }
    })
    .await;
    assert!(
        ended.is_ok(),
        "the stream should end when its key is removed"
    );
}

#[tokio::test]
async fn only_loma_may_call_from_a_browser() {
    let s = state();
    let pre = |origin: &str| {
        Request::builder()
            .method("OPTIONS")
            .uri("/api/devices")
            .header(header::ORIGIN, origin)
            .header(header::ACCESS_CONTROL_REQUEST_METHOD, "GET")
            .header(header::ACCESS_CONTROL_REQUEST_HEADERS, "authorization")
            .body(Body::empty())
            .unwrap()
    };
    let (_, _, h) = send(&s, pre("https://azarcore.github.io")).await;
    assert_eq!(
        h.get(header::ACCESS_CONTROL_ALLOW_ORIGIN).unwrap(),
        "https://azarcore.github.io"
    );
    let (_, _, h) = send(&s, pre("http://localhost:8080")).await;
    assert!(h.get(header::ACCESS_CONTROL_ALLOW_ORIGIN).is_some());
    let (_, _, h) = send(&s, pre("https://evil.example")).await;
    assert!(h.get(header::ACCESS_CONTROL_ALLOW_ORIGIN).is_none());
}

#[tokio::test]
async fn the_hub_page_shows_a_code_qr_and_device_login() {
    let s = state();
    s.store.set_setting("mqtt-password", "pw123").unwrap();
    let (status, body, _) = send(&s, get("/", None)).await;
    assert_eq!(status, StatusCode::OK);
    let code = s
        .store
        .open_code(s.now())
        .unwrap()
        .expect("the page opens a code");
    assert!(body.contains(&code));
    assert!(body.contains("<svg"));
    assert!(body.contains("pw123"));
    // a form post from another site is refused
    let req = Request::post("/demo")
        .header(header::ORIGIN, "https://evil.example")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from("on=1"))
        .unwrap();
    assert_eq!(send(&s, req).await.0, StatusCode::FORBIDDEN);
    let key = paired(&s).await;
    let (_, body, _) = send(&s, get("/api/device-login", Some(&key))).await;
    assert!(body.contains("pw123") && body.contains("1883"), "{body}");
    let _ = Live::default();
}

#[tokio::test]
async fn only_the_hubs_own_addresses_are_answered() {
    let s = state();
    let with_host = |host: &str| {
        Request::get("/")
            .header(header::HOST, host)
            .body(Body::empty())
            .unwrap()
    };
    // DNS rebinding: another site's name pointed at the Hub
    assert_eq!(
        send(&s, with_host("evil.example")).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        send(&s, with_host("evil.example:7811")).await.0,
        StatusCode::FORBIDDEN
    );
    for ok in [
        "192.168.1.20:7811",
        "localhost:7811",
        "127.0.0.1:17811",
        "loma-hub.local:7811",
        "mypc.local:7811",
        "10.0.0.5:7811",
    ] {
        assert_eq!(send(&s, with_host(ok)).await.0, StatusCode::OK, "{ok}");
    }
    // the Tailscale address once remote access is on
    *s.remote.write().unwrap() = Some("https://loma-hub.tail1.ts.net".into());
    let api = Request::get("/api/info")
        .header(header::HOST, "loma-hub.tail1.ts.net")
        .body(Body::empty())
        .unwrap();
    assert_eq!(send(&s, api).await.0, StatusCode::OK);
}

#[tokio::test]
async fn the_hub_page_is_for_the_home_network_only() {
    let s = state();
    // through `tailscale serve`, requests carry forwarding headers
    let through_serve = |method: &str, path: &str| {
        Request::builder()
            .method(method)
            .uri(path)
            .header("x-forwarded-for", "100.101.102.103")
            .header("tailscale-user-login", "someone@example.com")
            .body(Body::empty())
            .unwrap()
    };
    assert_eq!(
        send(&s, through_serve("GET", "/")).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        send(&s, through_serve("POST", "/demo")).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        send(&s, through_serve("POST", "/keys/1/remove")).await.0,
        StatusCode::FORBIDDEN
    );
    // Loma's API still works through it
    assert_eq!(
        send(&s, through_serve("GET", "/api/info")).await.0,
        StatusCode::OK
    );
}

fn post_json(path: &str, key: &str, body: &str) -> Request<Body> {
    Request::post(path)
        .header(header::AUTHORIZATION, format!("Bearer {key}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

#[tokio::test]
async fn switching_a_device_through_the_api() {
    let s = state();
    loma_hub::mqtt::on_message(
        &s,
        "loma/announce/demo-valve",
        br#"{"name":"Bed valve","brand":"demo","switch":true}"#,
        0,
    );
    let req = Request::post("/api/devices/demo-valve/switch")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"on":true}"#))
        .unwrap();
    assert_eq!(send(&s, req).await.0, StatusCode::UNAUTHORIZED);
    let key = paired(&s).await;
    let (status, _, _) = send(
        &s,
        post_json(
            "/api/devices/demo-valve/switch",
            &key,
            r#"{"on":true,"minutes":5}"#,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED);
    let sent = s.sent.lock().unwrap().clone();
    assert_eq!(sent.len(), 1);
    assert_eq!(
        (sent[0].device.as_str(), sent[0].on, sent[0].auto_off_s),
        ("demo-valve", true, Some(330))
    );
    assert_eq!(
        send(
            &s,
            post_json(
                "/api/devices/demo-valve/switch",
                &key,
                r#"{"on":true,"minutes":500}"#
            )
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        send(
            &s,
            post_json("/api/devices/nothing/switch", &key, r#"{"on":true}"#)
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );

    // the device answers: Loma hears it live, history says who
    let mut rx = s.live.subscribe();
    loma_hub::mqtt::on_message(&s, "loma/state/demo-valve", br#"{"on":true}"#, 1000);
    let ev = rx.try_recv().unwrap();
    assert!(
        matches!(ev, loma_hub::mqtt::LiveEvent::Switch { ref device, .. } if device == "demo-valve"),
        "{ev:?}"
    );
    let (_, body, _) = send(
        &s,
        get(
            "/api/devices/demo-valve/switch-history?from=0&to=999999999",
            Some(&key),
        ),
    )
    .await;
    assert!(
        body.contains(r#""who":"Test""#) && body.contains(r#""on":true"#),
        "{body}"
    );
    let (_, body, _) = send(&s, get("/api/devices", Some(&key))).await;
    assert!(
        body.contains(r#""switch":{"kind":"valve","state":"on""#),
        "{body}"
    );

    // kind and default minutes
    let req = Request::patch("/api/devices/demo-valve")
        .header(header::AUTHORIZATION, format!("Bearer {key}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"kind":"light","minutes":15}"#))
        .unwrap();
    assert_eq!(send(&s, req).await.0, StatusCode::NO_CONTENT);
    let info = s.store.switch_info("demo-valve").unwrap().unwrap();
    assert_eq!(
        (info.kind, info.minutes),
        (loma_hub::store::SwitchKind::Light, 15)
    );

    // the Hub says it can switch
    let (_, body, _) = send(&s, get("/api/info", None)).await;
    assert!(body.contains(r#""features":["switches""#), "{body}");
}

// --- automations -----------------------------------------------------------

fn json_req(method: &str, path: &str, key: &str, body: &str) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(path)
        .header(header::AUTHORIZATION, format!("Bearer {key}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

fn with_valve(s: &AppState) {
    loma_hub::mqtt::on_message(
        s,
        "loma/announce/demo-valve",
        br#"{"name":"Bed valve","brand":"demo","switch":true}"#,
        0,
    );
}

const MORNING: &str = r#"{"name":"Morning watering","switch":"demo-valve",
  "when":{"type":"time","times":[[6,0]],"days":[]},
  "action":{"type":"on","until":{"type":"minutes","minutes":10}}}"#;

#[tokio::test]
async fn automations_need_a_key() {
    let s = state();
    for (m, p) in [
        ("GET", "/api/automations"),
        ("POST", "/api/automations"),
        ("PUT", "/api/automations/1"),
        ("DELETE", "/api/automations/1"),
        ("POST", "/api/automations/1/pause"),
        ("POST", "/api/automations/pause-all"),
        ("GET", "/api/automations/1/events"),
        ("PUT", "/api/place"),
    ] {
        assert_eq!(
            send(&s, json_req(m, p, "wrong", "{}")).await.0,
            StatusCode::UNAUTHORIZED,
            "{m} {p}"
        );
    }
}

#[tokio::test]
async fn create_list_update_delete() {
    let s = state();
    with_valve(&s);
    let key = paired(&s).await;
    let (status, body, _) = send(&s, post_json("/api/automations", &key, MORNING)).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let id = serde_json::from_str::<serde_json::Value>(&body).unwrap()["id"]
        .as_i64()
        .unwrap();
    let (_, body, _) = send(&s, get("/api/automations", Some(&key))).await;
    let v: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(v["rules"][0]["name"], "Morning watering");
    assert!(v["rules"][0]["next"].is_i64(), "{body}");
    assert_eq!(v["paused_all"], false);
    assert_eq!(v["clock_ok"], true);

    let renamed = MORNING.replace("Morning watering", "Early watering");
    let (status, _, _) = send(
        &s,
        json_req("PUT", &format!("/api/automations/{id}"), &key, &renamed),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(s.store.rules().unwrap()[0].name, "Early watering");
    assert_eq!(
        send(&s, json_req("PUT", "/api/automations/999", &key, &renamed))
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    let (status, _, _) = send(
        &s,
        json_req("DELETE", &format!("/api/automations/{id}"), &key, ""),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(s.store.rules().unwrap().is_empty());
}

#[tokio::test]
async fn bad_rule_is_400_with_reason() {
    let s = state();
    with_valve(&s);
    let key = paired(&s).await;
    let off = MORNING.replace(
        r#"{"type":"on","until":{"type":"minutes","minutes":10}}"#,
        r#"{"type":"off"}"#,
    );
    let (status, body, _) = send(&s, post_json("/api/automations", &key, &off)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body.contains("valves close by themselves"), "{body}");
}

#[tokio::test]
async fn pause_and_resume_clears_strikes() {
    let s = state();
    with_valve(&s);
    let key = paired(&s).await;
    let (_, body, _) = send(&s, post_json("/api/automations", &key, MORNING)).await;
    let id = serde_json::from_str::<serde_json::Value>(&body).unwrap()["id"]
        .as_i64()
        .unwrap();
    let mut st = s.store.rule_state(id).unwrap();
    st.strikes = 3;
    s.store.set_rule_state(id, &st).unwrap();
    s.store
        .set_paused(id, true, Some("Watered 3 times".into()))
        .unwrap();
    let path = format!("/api/automations/{id}/pause");
    let (status, _, _) = send(&s, post_json(&path, &key, r#"{"paused":false}"#)).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let r = s.store.rules().unwrap().remove(0);
    assert!(!r.paused);
    assert_eq!(r.paused_reason, None);
    assert_eq!(s.store.rule_state(id).unwrap().strikes, 0);
    let (status, _, _) = send(
        &s,
        post_json("/api/automations/pause-all", &key, r#"{"paused":true}"#),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(s.store.paused_all().unwrap());
}

#[tokio::test]
async fn place_is_set_and_checked() {
    let s = state();
    let key = paired(&s).await;
    let good = r#"{"time_zone":"Europe/Amsterdam","location":{"lat":52.37,"lon":4.9}}"#;
    assert_eq!(
        send(&s, json_req("PUT", "/api/place", &key, good)).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        s.store.place().unwrap().time_zone.as_deref(),
        Some("Europe/Amsterdam")
    );
    let bad = r#"{"time_zone":"Mars/Olympus","location":null}"#;
    let (status, body, _) = send(&s, json_req("PUT", "/api/place", &key, bad)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body.contains("unknown time zone"), "{body}");
}

#[tokio::test]
async fn info_lists_automations() {
    let s = state();
    let (_, body, _) = send(&s, get("/api/info", None)).await;
    assert!(
        body.contains(r#""features":["switches","automations"]"#),
        "{body}"
    );
}

#[tokio::test]
async fn a_rule_fires_through_the_hubs_tick() {
    let s = state();
    with_valve(&s);
    let key = paired(&s).await;
    send(&s, post_json("/api/automations", &key, MORNING)).await;
    let mut live = s.live.subscribe();
    // 6:00 UTC (no place set) on the second day after the epoch
    let six = 86_400_000 + 6 * 3_600_000;
    loma_hub::mqtt::tick(&s, six);
    let sent = s.sent.lock().unwrap().clone();
    assert_eq!(sent.len(), 1);
    assert!(sent[0].on && sent[0].device == "demo-valve");
    let mut fired = false;
    while let Ok(e) = live.try_recv() {
        if matches!(e, loma_hub::mqtt::LiveEvent::Rule { ref outcome, .. } if outcome == "fired") {
            fired = true;
        }
    }
    assert!(fired, "Loma hears it fired");
}

#[tokio::test]
async fn turning_the_demo_on_adds_paused_example_rules_once() {
    let s = state();
    let demo_on = || {
        Request::post("/demo")
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(Body::from("on=1"))
            .unwrap()
    };
    send(&s, demo_on()).await;
    send(&s, demo_on()).await;
    let rules = s.store.rules().unwrap();
    let names: Vec<&str> = rules.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, vec!["Demo morning watering", "Demo porch light"]);
    assert!(rules.iter().all(|r| r.paused));
}

#[tokio::test]
async fn changing_the_place_restarts_rule_times() {
    let s = state();
    with_valve(&s);
    let key = paired(&s).await;
    let (_, body, _) = send(&s, post_json("/api/automations", &key, MORNING)).await;
    let id = serde_json::from_str::<serde_json::Value>(&body).unwrap()["id"]
        .as_i64()
        .unwrap();
    let mut st = s.store.rule_state(id).unwrap();
    st.last_due = Some(5);
    s.store.set_rule_state(id, &st).unwrap();
    let good = r#"{"time_zone":"Europe/Amsterdam","location":null}"#;
    send(&s, json_req("PUT", "/api/place", &key, good)).await;
    assert_eq!(s.store.rule_state(id).unwrap().last_due, Some(s.now()));
}

#[tokio::test]
async fn editing_a_rule_keeps_its_pause() {
    let s = state();
    with_valve(&s);
    let key = paired(&s).await;
    let (_, body, _) = send(&s, post_json("/api/automations", &key, MORNING)).await;
    let id = serde_json::from_str::<serde_json::Value>(&body).unwrap()["id"]
        .as_i64()
        .unwrap();
    s.store
        .set_paused(id, true, Some("Watered 3 times".into()))
        .unwrap();
    let renamed = MORNING.replace("Morning watering", "Early watering");
    send(
        &s,
        json_req("PUT", &format!("/api/automations/{id}"), &key, &renamed),
    )
    .await;
    let r = s.store.rules().unwrap().remove(0);
    assert_eq!(r.name, "Early watering");
    assert!(r.paused, "only Resume resumes");
    assert_eq!(r.paused_reason.as_deref(), Some("Watered 3 times"));
}
