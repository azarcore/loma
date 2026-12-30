//! The HTTP side of the Hub: Loma's API (JSON, a live stream) and the Hub page.

use std::collections::HashMap;
use std::convert::Infallible;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use axum::extract::{ConnectInfo, Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use tokio::sync::broadcast::error::RecvError;
use tower_http::cors::{AllowOrigin, CorsLayer};

use crate::mqtt::{Live, LiveEvent};
use crate::pairing::Throttle;
use crate::store::{DeviceState, ReadingKind, Store, StoreError};

/// The site Loma is served from.
pub const LOMA_ORIGIN: &str = "https://azarcore.github.io";
/// Where pairing links open Loma.
pub const LOMA_URL: &str = "https://azarcore.github.io/loma/";

/// Facts about this Hub shown to Loma and on the Hub page.
#[derive(Clone, Debug)]
pub struct HubInfo {
    pub version: String,
    /// This computer's address on the home network.
    pub lan_host: String,
    pub port: u16,
}

#[derive(Clone)]
pub struct AppState {
    pub store: Arc<Store>,
    pub live: Live,
    pub throttle: Arc<Mutex<Throttle>>,
    pub info: Arc<HubInfo>,
    /// The Hub's https address once remote access is on.
    pub remote: Arc<RwLock<Option<String>>>,
    /// Turn the demo sensors on or off (publishes to Node-RED).
    pub demo: Arc<dyn Fn(bool) + Send + Sync>,
    pub clock: Arc<dyn Fn() -> i64 + Send + Sync>,
    /// The remote-access part of the Hub page (filled in by `tailscale`).
    pub remote_block: Arc<dyn Fn(&AppState) -> String + Send + Sync>,
    /// Remote access, when this Hub can offer it.
    pub tailscale: Option<Arc<dyn crate::tailscale::Tailscale>>,
    /// True once the https address is being served.
    pub served: Arc<std::sync::atomic::AtomicBool>,
    pub switcher: Arc<Mutex<crate::switcher::Switcher>>,
    pub automator: Arc<Mutex<crate::automator::Automator>>,
    /// Send a command to a device (publishes it over MQTT).
    pub command: Arc<dyn Fn(crate::switcher::Command) + Send + Sync>,
    /// Commands sent by the test command sink (tests only).
    pub sent: Arc<Mutex<Vec<crate::switcher::Command>>>,
}

impl AppState {
    pub fn now(&self) -> i64 {
        (self.clock)()
    }

    /// The address Loma should use: the https one when remote access is on.
    pub fn address(&self) -> String {
        self.remote
            .read()
            .ok()
            .and_then(|r| r.clone())
            .unwrap_or_else(|| format!("http://{}:{}", self.info.lan_host, self.info.port))
    }

    /// A state for tests: memory store, fixed-ish clock, no MQTT.
    pub fn for_tests(store: Arc<Store>) -> AppState {
        let sent: Arc<Mutex<Vec<crate::switcher::Command>>> = Arc::new(Mutex::new(Vec::new()));
        let sink = sent.clone();
        AppState {
            switcher: Arc::new(Mutex::new(crate::switcher::Switcher::new(store.clone()))),
            automator: Arc::new(Mutex::new(crate::automator::Automator::new(store.clone()))),
            command: Arc::new(move |c| sink.lock().unwrap_or_else(|e| e.into_inner()).push(c)),
            sent,
            store,
            live: Live::default(),
            throttle: Arc::new(Mutex::new(Throttle::default())),
            info: Arc::new(HubInfo {
                version: "test".into(),
                lan_host: "192.168.1.20".into(),
                port: 7811,
            }),
            remote: Arc::new(RwLock::new(None)),
            demo: Arc::new(|_| {}),
            clock: Arc::new(|| 1_000_000),
            remote_block: Arc::new(|_| String::new()),
            tailscale: None,
            served: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        }
    }
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn loma_origin(origin: &HeaderValue) -> bool {
    let o = origin.as_bytes();
    o == LOMA_ORIGIN.as_bytes()
        || o.starts_with(b"http://localhost:")
        || o.starts_with(b"http://127.0.0.1:")
        || o == b"http://localhost"
        || o == b"http://127.0.0.1"
}

pub fn router(state: AppState) -> Router {
    let cors = CorsLayer::new()
        .allow_origin(AllowOrigin::predicate(|o, _| loma_origin(o)))
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PATCH,
            Method::PUT,
            Method::DELETE,
        ])
        .allow_headers([header::AUTHORIZATION, header::CONTENT_TYPE]);
    Router::new()
        .route("/api/info", get(info))
        .route("/api/pair", post(pair))
        .route("/api/devices", get(devices))
        .route("/api/devices/{id}", patch(set_device))
        .route("/api/devices/{id}/history", get(history))
        .route("/api/devices/{id}/switch", post(switch))
        .route("/api/devices/{id}/switch-history", get(switch_history))
        .route("/api/device-login", get(device_login))
        .route(
            "/api/automations",
            get(crate::automations_api::list).post(crate::automations_api::create),
        )
        .route(
            "/api/automations/pause-all",
            post(crate::automations_api::pause_all),
        )
        .route(
            "/api/automations/{id}",
            axum::routing::put(crate::automations_api::update)
                .delete(crate::automations_api::remove),
        )
        .route(
            "/api/automations/{id}/pause",
            post(crate::automations_api::pause),
        )
        .route(
            "/api/automations/{id}/events",
            get(crate::automations_api::events),
        )
        .route(
            "/api/place",
            axum::routing::put(crate::automations_api::set_place),
        )
        .route("/api/live", get(live))
        .route("/", get(crate::page::page))
        .route("/code", post(crate::page::new_code))
        .route("/demo", post(crate::page::demo))
        .route("/keys/{id}/remove", post(crate::page::remove_key))
        .route("/remote/on", post(crate::page::remote_on))
        .layer(axum::middleware::from_fn_with_state(state.clone(), guard))
        .layer(cors)
        .with_state(state)
}

/// Serve the Hub, telling `guard` who each request comes from.
pub async fn serve(listener: tokio::net::TcpListener, state: AppState) -> std::io::Result<()> {
    let app = router(state).into_make_service_with_connect_info::<SocketAddr>();
    axum::serve(listener, app).await
}

/// The names this Hub answers to: its home-network address, this computer,
/// the Raspberry Pi name, and its Tailscale address once remote access is on.
/// Anything else is another site pointing its name at the Hub (DNS rebinding).
fn known_host(s: &AppState, host: &str) -> bool {
    let name = host
        .rsplit_once(':')
        .filter(|(_, port)| port.chars().all(|c| c.is_ascii_digit()))
        .map_or(host, |(name, _)| name)
        .to_ascii_lowercase();
    let remote = s
        .remote
        .read()
        .ok()
        .and_then(|r| r.clone())
        .unwrap_or_default();
    let remote = remote.trim_start_matches("https://").trim_end_matches('/');
    // a home-network address typed by hand, or a `.local` name (only resolved
    // on the home network) can't be another site's
    let private_ip = name
        .parse::<std::net::Ipv4Addr>()
        .is_ok_and(|ip| ip.is_private() || ip.is_loopback() || ip.is_link_local());
    name == s.info.lan_host.to_ascii_lowercase()
        || ["localhost", "loma-hub"].contains(&name.as_str())
        || name.ends_with(".local")
        || private_ip
        || (!remote.is_empty() && name == remote)
}

/// True when the request came through `tailscale serve` (or another proxy).
fn proxied(headers: &HeaderMap) -> bool {
    headers.contains_key("x-forwarded-for") || headers.contains_key("tailscale-user-login")
}

/// True when a request may have come through Tailscale. The Hub's own
/// Tailscale passes connections on from this computer's loopback address, with
/// nothing else to tell them apart, so that address counts whenever this Hub
/// has Tailscale. Tailscale's own addresses are the computer's, not the Hub's.
fn through_tailscale(s: &AppState, from: Option<IpAddr>) -> bool {
    let Some(from) = from.map(|ip| ip.to_canonical()) else {
        return s.tailscale.is_some();
    };
    let tailscale_address = match from {
        // 100.64.0.0/10
        IpAddr::V4(ip) => ip.octets()[0] == 100 && ip.octets()[1] & 0xc0 == 64,
        // fd7a:115c:a1e0::/48
        IpAddr::V6(ip) => ip.segments()[..3] == [0xfd7a, 0x115c, 0xa1e0],
    };
    tailscale_address || (from.is_loopback() && s.tailscale.is_some())
}

/// Refuse unknown host names everywhere, and the Hub page (pairing code,
/// device login, its buttons) unless the request comes straight from the
/// home network.
async fn guard(
    State(s): State<AppState>,
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    let headers = req.headers();
    if let Some(host) = headers.get(header::HOST).and_then(|h| h.to_str().ok())
        && !known_host(&s, host)
    {
        return error(StatusCode::FORBIDDEN, "unknown address");
    }
    let from = req
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|c| c.0.ip());
    if !req.uri().path().starts_with("/api/") && (proxied(headers) || through_tailscale(&s, from)) {
        return crate::page::home_only(&s);
    }
    next.run(req).await
}

pub(crate) fn error(status: StatusCode, msg: &str) -> Response {
    (status, Json(json!({ "error": msg }))).into_response()
}

pub(crate) fn db_error(e: StoreError) -> Response {
    match e {
        StoreError::NoDevice => error(StatusCode::NOT_FOUND, "no such device"),
        e => {
            eprintln!("store: {e}");
            error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "the Hub couldn't read its data",
            )
        }
    }
}

/// The paired key in `Authorization: Bearer …`, or (for the live stream
/// only) `?key=`.
pub(crate) fn key_id(s: &AppState, headers: &HeaderMap, query_key: Option<&str>) -> Option<i64> {
    let bearer = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));
    let key = bearer.or(query_key)?;
    s.store.check_key(key).ok().flatten()
}

pub(crate) fn unauthorized() -> Response {
    error(StatusCode::UNAUTHORIZED, "pair with this Hub first")
}

async fn info(State(s): State<AppState>) -> Response {
    let paired = s.store.keys().map(|k| !k.is_empty()).unwrap_or(false);
    let remote = s.remote.read().ok().and_then(|r| r.clone());
    Json(json!({
        "name": "Loma Hub",
        "version": s.info.version,
        "paired": paired,
        "features": ["switches", "automations"],
        "remote": remote,
    }))
    .into_response()
}

#[derive(Deserialize)]
struct PairBody {
    code: String,
    #[serde(default)]
    label: String,
}

async fn pair(State(s): State<AppState>, Json(b): Json<PairBody>) -> Response {
    let now = s.now();
    {
        let mut t = s.throttle.lock().unwrap_or_else(|e| e.into_inner());
        if !t.allow(now) {
            return error(
                StatusCode::TOO_MANY_REQUESTS,
                "too many wrong codes: try again in a minute",
            );
        }
    }
    match s.store.pair(b.code.trim(), &b.label, now) {
        Ok(Some(key)) => Json(json!({ "key": key })).into_response(),
        Ok(None) => {
            s.throttle
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .wrong(now);
            error(
                StatusCode::FORBIDDEN,
                "that code didn't work: check it, or make a new one on the Hub page",
            )
        }
        Err(e) => db_error(e),
    }
}

async fn devices(State(s): State<AppState>, headers: HeaderMap) -> Response {
    if key_id(&s, &headers, None).is_none() {
        return unauthorized();
    }
    match s.store.devices() {
        Ok(d) => Json(d).into_response(),
        Err(e) => db_error(e),
    }
}

#[derive(Deserialize)]
struct DevicePatch {
    name: Option<String>,
    state: Option<DeviceState>,
    kind: Option<crate::store::SwitchKind>,
    minutes: Option<u32>,
}

async fn set_device(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(p): Json<DevicePatch>,
) -> Response {
    if key_id(&s, &headers, None).is_none() {
        return unauthorized();
    }
    if let Some(m) = p.minutes
        && !(1..=120).contains(&m)
    {
        return error(StatusCode::BAD_REQUEST, "minutes must be 1 to 120");
    }
    if (p.name.is_some() || p.state.is_some())
        && let Err(e) = s.store.set_device(&id, p.name, p.state)
    {
        return db_error(e);
    }
    if (p.kind.is_some() || p.minutes.is_some())
        && let Err(e) = s.store.set_switch(&id, p.kind, p.minutes)
    {
        return db_error(e);
    }
    if let Some(i) = s.store.switch_info(&id).ok().flatten() {
        s.live.send(LiveEvent::Switch {
            device: id.clone(),
            state: i.state,
            run_ends: i.run_ends,
        });
    }
    StatusCode::NO_CONTENT.into_response()
}

#[derive(Deserialize)]
struct SwitchBody {
    on: bool,
    minutes: Option<u32>,
}

async fn switch(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(b): Json<SwitchBody>,
) -> Response {
    let Some(key) = key_id(&s, &headers, None) else {
        return unauthorized();
    };
    let now = s.now();
    // the lock is held until the commands are queued: two phones can't swap order
    let mut sw = s.switcher.lock().unwrap_or_else(|e| e.into_inner());
    let result = sw.request(&id, b.on, b.minutes, crate::store::Who::Key(key), now);
    match result {
        Ok(commands) => {
            // everyone sees the run start (or end) at once; the state follows
            // when the device answers
            let events = s
                .store
                .switch_info(&id)
                .ok()
                .flatten()
                .map(|i| crate::switcher::SwitchEventOut::State {
                    device: id.clone(),
                    state: i.state,
                    run_ends: i.run_ends,
                })
                .into_iter()
                .collect();
            crate::mqtt::apply(&s, (commands, events));
            StatusCode::ACCEPTED.into_response()
        }
        Err(crate::switcher::SwitchError::NotASwitch) => {
            error(StatusCode::NOT_FOUND, "not a switch")
        }
        Err(crate::switcher::SwitchError::BadMinutes) => {
            error(StatusCode::BAD_REQUEST, "minutes must be 1 to 120")
        }
    }
}

async fn switch_history(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    if key_id(&s, &headers, None).is_none() {
        return unauthorized();
    }
    let from = q
        .get("from")
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(0);
    let to = q
        .get("to")
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(i64::MAX);
    match s.store.switch_history(&id, from, to) {
        Ok(h) => {
            let rows: Vec<_> = h
                .into_iter()
                .map(|e| {
                    let who = match e.who {
                        crate::store::Who::Key(k) => s
                            .store
                            .key_label(k)
                            .ok()
                            .flatten()
                            .unwrap_or_else(|| "removed".into()),
                        crate::store::Who::Timer => "timer".into(),
                        crate::store::Who::Device => "device".into(),
                        crate::store::Who::Restart => "restart".into(),
                        crate::store::Who::Rule(name) => name,
                    };
                    json!({ "at": e.at, "on": e.on, "who": who })
                })
                .collect();
            Json(rows).into_response()
        }
        Err(e) => db_error(e),
    }
}

async fn history(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    if key_id(&s, &headers, None).is_none() {
        return unauthorized();
    }
    let kind = q.get("kind").and_then(|k| ReadingKind::parse(k));
    let from = q.get("from").and_then(|v| v.parse::<i64>().ok());
    let to = q.get("to").and_then(|v| v.parse::<i64>().ok());
    let (Some(kind), Some(from), Some(to)) = (kind, from, to) else {
        return error(StatusCode::BAD_REQUEST, "needs kind, from and to");
    };
    match s.store.history(&id, kind, from, to) {
        Ok(h) => Json(h).into_response(),
        Err(e) => db_error(e),
    }
}

async fn device_login(State(s): State<AppState>, headers: HeaderMap) -> Response {
    if key_id(&s, &headers, None).is_none() {
        return unauthorized();
    }
    let password = s
        .store
        .setting("mqtt-password")
        .ok()
        .flatten()
        .unwrap_or_default();
    Json(json!({
        "host": s.info.lan_host,
        "port": 1883,
        "username": "loma",
        "password": password,
    }))
    .into_response()
}

async fn live(
    State(s): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    // listen first, so a removal right after the check isn't missed
    let rx = s.live.subscribe();
    let Some(id) = key_id(&s, &headers, q.get("key").map(String::as_str)) else {
        return unauthorized();
    };
    let store = s.store.clone();
    let stream = futures::stream::unfold((rx, store), move |(mut rx, store)| async move {
        loop {
            match rx.recv().await {
                Ok(LiveEvent::Reading {
                    device,
                    kind,
                    value,
                    at,
                }) => {
                    let data = json!({ "device": device, "kind": kind, "value": value, "at": at });
                    let e = Event::default().event("reading").data(data.to_string());
                    return Some((Ok::<_, Infallible>(e), (rx, store)));
                }
                Ok(LiveEvent::Switch {
                    device,
                    state,
                    run_ends,
                }) => {
                    let data = json!({ "device": device, "state": state, "run_ends": run_ends });
                    let e = Event::default().event("switch").data(data.to_string());
                    return Some((Ok::<_, Infallible>(e), (rx, store)));
                }
                Ok(LiveEvent::Rule {
                    rule,
                    outcome,
                    reason,
                }) => {
                    let data = json!({ "rule": rule, "outcome": outcome, "reason": reason });
                    let e = Event::default().event("rule").data(data.to_string());
                    return Some((Ok::<_, Infallible>(e), (rx, store)));
                }
                Ok(LiveEvent::RulesChanged) => {
                    let e = Event::default().event("rules_changed").data("{}");
                    return Some((Ok::<_, Infallible>(e), (rx, store)));
                }
                Ok(LiveEvent::NoAnswer { device }) => {
                    let data = json!({ "device": device });
                    let e = Event::default().event("no_answer").data(data.to_string());
                    return Some((Ok::<_, Infallible>(e), (rx, store)));
                }
                // when it fell behind, a removal may be among what it missed
                Ok(LiveEvent::KeysChanged) | Err(RecvError::Lagged(_)) => {
                    if !matches!(store.key_label(id), Ok(Some(_))) {
                        return None;
                    }
                }
                Err(RecvError::Closed) => return None,
            }
        }
    });
    Sse::new(stream)
        .keep_alive(KeepAlive::new().interval(Duration::from_secs(20)))
        .into_response()
}
