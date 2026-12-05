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
