//! Loma's side of the Loma Hub: the saved connection, pairing, the device
//! list and the live stream of readings.

use std::time::Duration;

use leptos::prelude::*;
use serde::{Deserialize, Serialize};
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;

const CONN_KEY: &str = "loma.hub";
const EN_UNREACHABLE: &str = loma_editor::strings::EN.hub_unreachable_hint;
/// The device list is fetched again this often while connected.
const REFRESH: Duration = Duration::from_secs(5 * 60);

/// The Hub this browser is paired with.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HubConn {
    pub address: String,
    pub key: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HubStatus {
    NotConnected,
    Connecting,
    Connected,
    /// Couldn't reach it; trying again.
    Unreachable,
}

/// A device on the Hub, as the Hub describes it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct DeviceView {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub brand: String,
    #[serde(default)]
    pub readings: Vec<String>,
    /// "new", "kept" or "hidden"
    pub state: String,
    /// (reading, value, unix ms)
    #[serde(default)]
    pub last: Vec<(String, f64, i64)>,
    /// Present when it can be switched.
    #[serde(default)]
    pub switch: Option<SwitchView>,
}

/// A switch as the Hub describes it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SwitchView {
    /// "valve", "plug", "light" or "other"
    pub kind: String,
    /// "unknown", "on", "off" or "failed"
    pub state: String,
    /// The usual run (valves), minutes.
    pub minutes: u32,
    /// When the current timed run ends (unix ms).
    pub run_ends: Option<i64>,
}

/// What Loma is waiting for on a switch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SwitchWait {
    /// Asked for on (true) or off (false); waiting for the device to say so.
    Switching(bool),
    NoAnswer,
}

impl DeviceView {
    /// The latest value of one reading.
    pub fn value(&self, kind: &str) -> Option<(f64, i64)> {
        self.last.iter().find(|l| l.0 == kind).map(|l| (l.1, l.2))
    }

    /// When anything was last heard from it.
    pub fn last_at(&self) -> Option<i64> {
        self.last.iter().map(|l| l.2).max()
    }
}

/// The Hub's automations, as it lists them.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct AutomationsView {
    pub rules: Vec<loma_editor::automation::RuleView>,
    pub paused_all: bool,
    pub place: loma_editor::automation::PlaceView,
    pub clock_ok: bool,
}

/// The Hub as the app sees it (provided as context).
#[derive(Clone, Copy)]
pub struct Hub {
    pub conn: RwSignal<Option<HubConn>>,
    pub status: RwSignal<HubStatus>,
    pub devices: RwSignal<Vec<DeviceView>>,
    /// Whether the Devices card is open.
    pub open: RwSignal<bool>,
    /// What the Hub can do (e.g. "switches").
    pub features: RwSignal<Vec<String>>,
    /// Switches waiting for their device, by device id.
    pub waiting: RwSignal<std::collections::HashMap<String, SwitchWait>>,
    /// Now (ms), ticking every second, for countdowns.
    pub clock: RwSignal<i64>,
    /// The Hub's automations (None until fetched, or on an older Hub).
    pub automations: RwSignal<Option<AutomationsView>>,
    /// The automation being made (id 0) or changed, if any.
    pub editing: RwSignal<Option<loma_editor::automation::RuleView>>,
    /// The latest switch request per device, so an older request's backup
    /// timer doesn't mark a newer one as unanswered.
    asks: StoredValue<std::collections::HashMap<String, u64>>,
    /// Bumped on each connection attempt, so stale retries stop.
    generation: RwSignal<u64>,
    /// The one device-list refresh loop that may run (older loops stop).
    refresh: StoredValue<u64>,
    /// Seconds before the next retry; doubles to a minute, back to 2 once the
    /// live stream opens.
    backoff: StoredValue<u64>,
    source: StoredValue<Option<web_sys::EventSource>, LocalStorage>,
}

fn storage() -> Option<web_sys::Storage> {
    web_sys::window().and_then(|w| w.local_storage().ok().flatten())
}

fn load_conn() -> Option<HubConn> {
    storage()
        .and_then(|s| s.get_item(CONN_KEY).ok().flatten())
        .and_then(|t| serde_json::from_str(&t).ok())
}

fn save_conn(c: Option<&HubConn>) {
    if let Some(s) = storage() {
        let _ = match c {
            Some(c) => s.set_item(CONN_KEY, &serde_json::to_string(c).unwrap_or_default()),
            None => s.remove_item(CONN_KEY),
        };
    }
}

/// An address as typed: no trailing slash, `https://` added when missing.
pub fn clean_address(a: &str) -> String {
    let a = a.trim().trim_end_matches('/');
    if a.starts_with("http://") || a.starts_with("https://") {
        a.to_string()
    } else {
        format!("https://{a}")
    }
}

/// A short name for this browser, shown on the Hub page.
fn device_label() -> String {
    let ua = web_sys::window()
        .and_then(|w| w.navigator().user_agent().ok())
        .unwrap_or_default();
    let what = if ua.contains("iPhone") {
        "iPhone"
    } else if ua.contains("iPad") {
        "iPad"
    } else if ua.contains("Android") {
        "Android phone"
    } else if ua.contains("Mac") {
        "Mac"
    } else if ua.contains("Windows") {
        "Windows computer"
    } else {
        "Browser"
    };
    format!("Loma on {what}")
}

/// One HTTP call to the Hub: (status, body). Errors mean it couldn't be reached.
async fn call(
    method: &str,
    url: &str,
    key: Option<&str>,
    body: Option<String>,
) -> Result<(u16, String), String> {
    let init = web_sys::RequestInit::new();
    init.set_method(method);
    init.set_mode(web_sys::RequestMode::Cors);
    let headers = web_sys::Headers::new().map_err(|_| "headers")?;
    if let Some(k) = key {
        let _ = headers.set("authorization", &format!("Bearer {k}"));
    }
    if let Some(b) = &body {
        let _ = headers.set("content-type", "application/json");
        init.set_body(&JsValue::from_str(b));
    }
    init.set_headers(&headers);
    let req = web_sys::Request::new_with_str_and_init(url, &init).map_err(|_| "bad address")?;
    let window = web_sys::window().ok_or("no window")?;
    let resp = wasm_bindgen_futures::JsFuture::from(window.fetch_with_request(&req))
        .await
        .map_err(|_| "unreachable".to_string())?;
    let resp: web_sys::Response = resp.dyn_into().map_err(|_| "no response")?;
    let text = wasm_bindgen_futures::JsFuture::from(resp.text().map_err(|_| "no body")?)
        .await
        .ok()
        .and_then(|t| t.as_string())
        .unwrap_or_default();
    Ok((resp.status(), text))
}

/// Why pairing didn't work, as a message for people.
pub fn pair_error(status: Option<u16>) -> &'static str {
    use loma_editor::strings::EN;
    match status {
        Some(403) => EN.pair_bad_code,
        Some(429) => EN.pair_wait,
        Some(_) => EN.pair_failed,
        None => EN.hub_unreachable_hint,
    }
}

impl Hub {
    fn new() -> Hub {
        Hub {
            conn: RwSignal::new(load_conn()),
            status: RwSignal::new(HubStatus::NotConnected),
            devices: RwSignal::new(Vec::new()),
            open: RwSignal::new(false),
            features: RwSignal::new(Vec::new()),
            waiting: RwSignal::new(Default::default()),
            clock: RwSignal::new(js_sys::Date::now() as i64),
            automations: RwSignal::new(None),
            editing: RwSignal::new(None),
            asks: StoredValue::new(Default::default()),
            generation: RwSignal::new(0),
            refresh: StoredValue::new(0),
            backoff: StoredValue::new(2),
            source: StoredValue::new_local(None),
        }
    }

    /// Pair with the Hub at `address` using `code`; on success this browser
    /// stays connected to it.
    pub async fn pair(self, address: &str, code: &str) -> Result<(), &'static str> {
        let address = clean_address(address);
        let body = serde_json::json!({ "code": code.trim(), "label": device_label() }).to_string();
        let (status, text) = call("POST", &format!("{address}/api/pair"), None, Some(body))
            .await
            .map_err(|_| pair_error(None))?;
        if status != 200 {
            return Err(pair_error(Some(status)));
        }
        let key = serde_json::from_str::<serde_json::Value>(&text)
            .ok()
            .and_then(|v| v["key"].as_str().map(String::from))
            .ok_or(pair_error(Some(status)))?;
        let conn = HubConn { address, key };
        save_conn(Some(&conn));
        self.conn.set(Some(conn));
        self.connect();
        Ok(())
    }

    /// Forget the Hub on this browser.
    pub fn disconnect(self) {
        self.stop();
        save_conn(None);
        self.conn.set(None);
        self.devices.set(Vec::new());
        self.status.set(HubStatus::NotConnected);
    }

    fn stop(self) {
        self.generation.update(|g| *g += 1);
        if let Some(Some(s)) = self.source.try_get_value() {
            s.close();
        }
        self.source.set_value(None);
    }

    /// (Re)connect: fetch devices and open the live stream; retries with
    /// growing pauses while the Hub can't be reached.
    pub fn connect(self) {
        self.stop();
        let Some(conn) = self.conn.get_untracked() else {
            self.status.set(HubStatus::NotConnected);
            return;
        };
        let generation = self.generation.get_untracked();
        if self.status.get_untracked() != HubStatus::Unreachable {
            self.status.set(HubStatus::Connecting);
        }
        leptos::task::spawn_local(async move {
            match self.fetch_devices(&conn).await {
                Ok(()) => {
                    if self.generation.get_untracked() == generation {
                        self.status.set(HubStatus::Connected);
                        self.open_stream(&conn, generation);
                        self.schedule_refresh(generation);
                    }
                }
                Err(401) => {
                    // the key was removed on the Hub page: pair again
                    self.disconnect();
                }
                Err(_) => self.retry_later(generation),
            }
        });
    }

    async fn fetch_devices(self, conn: &HubConn) -> Result<(), u16> {
        let (status, text) = call(
            "GET",
            &format!("{}/api/devices", conn.address),
            Some(&conn.key),
            None,
        )
        .await
        .map_err(|_| 0u16)?;
        if status != 200 {
            return Err(status);
        }
        let list: Vec<DeviceView> = serde_json::from_str(&text).map_err(|_| 0u16)?;
        self.devices.set(list);
        if let Ok((200, info)) =
            call("GET", &format!("{}/api/info", conn.address), None, None).await
        {
            let features = serde_json::from_str::<serde_json::Value>(&info)
                .ok()
                .and_then(|v| {
                    v["features"].as_array().map(|a| {
                        a.iter()
                            .filter_map(|f| f.as_str().map(String::from))
                            .collect::<Vec<_>>()
                    })
                })
                .unwrap_or_default();
            self.features.set(features);
            self.fetch_automations().await;
        }
        Ok(())
    }

    fn retry_later(self, generation: u64) {
        if self.generation.get_untracked() != generation {
            return;
        }
        self.status.set(HubStatus::Unreachable);
        let seconds = self.backoff.get_value();
        self.backoff.set_value((seconds * 2).min(60));
        set_timeout(
            move || {
                if self.generation.get_untracked() == generation {
                    self.connect_after_wait();
                }
            },
            Duration::from_secs(seconds),
        );
    }

    fn connect_after_wait(self) {
        let Some(conn) = self.conn.get_untracked() else {
            return;
        };
        let generation = self.generation.get_untracked();
        leptos::task::spawn_local(async move {
            match self.fetch_devices(&conn).await {
                Ok(()) if self.generation.get_untracked() == generation => {
                    self.status.set(HubStatus::Connected);
                    self.open_stream(&conn, generation);
                    self.schedule_refresh(generation);
                }
                Ok(()) => {}
                Err(401) => self.disconnect(),
                Err(_) => self.retry_later(generation),
            }
        });
    }

    /// Fetch the device list every few minutes; starting a new loop stops
    /// any older one.
    fn schedule_refresh(self, generation: u64) {
        let token = self.refresh.get_value() + 1;
        self.refresh.set_value(token);
        set_timeout(
            move || {
                let Some(conn) = self.conn.get_untracked() else {
                    return;
                };
                if self.generation.get_untracked() != generation
                    || self.refresh.get_value() != token
                {
                    return;
                }
                leptos::task::spawn_local(async move {
                    let _ = self.fetch_devices(&conn).await;
                    self.schedule_refresh(generation);
                });
            },
            REFRESH,
        );
    }

    fn open_stream(self, conn: &HubConn, generation: u64) {
        let url = format!("{}/api/live?key={}", conn.address, conn.key);
        let Ok(source) = web_sys::EventSource::new(&url) else {
            return self.retry_later(generation);
        };
        let on_reading =
            Closure::<dyn FnMut(web_sys::MessageEvent)>::new(move |e: web_sys::MessageEvent| {
                let Some(text) = e.data().as_string() else {
                    return;
                };
                let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else {
                    return;
                };
                let (Some(device), Some(kind), Some(value), Some(at)) = (
                    v["device"].as_str(),
                    v["kind"].as_str(),
                    v["value"].as_f64(),
                    v["at"].as_i64(),
                ) else {
                    return;
                };
                let mut unknown = false;
                self.devices
                    .update(|ds| match ds.iter_mut().find(|d| d.id == device) {
                        Some(d) => match d.last.iter_mut().find(|l| l.0 == kind) {
                            Some(l) => *l = (kind.to_string(), value, at),
                            None => d.last.push((kind.to_string(), value, at)),
                        },
                        None => unknown = true,
                    });
                if unknown {
                    // a device we haven't listed yet: fetch the list again
                    if let Some(conn) = self.conn.get_untracked() {
                        leptos::task::spawn_local(async move {
                            let _ = self.fetch_devices(&conn).await;
                        });
                    }
                }
            });
        let _ =
            source.add_event_listener_with_callback("reading", on_reading.as_ref().unchecked_ref());
        on_reading.forget();
        let on_switch =
            Closure::<dyn FnMut(web_sys::MessageEvent)>::new(move |e: web_sys::MessageEvent| {
                let Some(text) = e.data().as_string() else {
                    return;
                };
                let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else {
                    return;
                };
                let (Some(device), Some(state)) = (v["device"].as_str(), v["state"].as_str())
                else {
                    return;
                };
                let run_ends = v["run_ends"].as_i64();
                self.devices.update(|ds| {
                    if let Some(sw) = ds
                        .iter_mut()
                        .find(|d| d.id == device)
                        .and_then(|d| d.switch.as_mut())
                    {
                        sw.state = state.to_string();
                        sw.run_ends = run_ends;
                    }
                });
                // the wait ends when the device reports what was asked for (a
                // run starting or ending first doesn't count), or that it failed
                self.waiting.update(|w| {
                    let done = match w.get(device) {
                        Some(SwitchWait::Switching(true)) => state == "on",
                        Some(SwitchWait::Switching(false)) => state == "off" || state == "failed",
                        Some(SwitchWait::NoAnswer) => {
                            state == "on" || state == "off" || state == "failed"
                        }
                        None => false,
                    };
                    if done {
                        w.remove(device);
                    }
                });
            });
        let _ =
            source.add_event_listener_with_callback("switch", on_switch.as_ref().unchecked_ref());
        on_switch.forget();
        let on_no_answer =
            Closure::<dyn FnMut(web_sys::MessageEvent)>::new(move |e: web_sys::MessageEvent| {
                let Some(text) = e.data().as_string() else {
                    return;
                };
                let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else {
                    return;
                };
                if let Some(device) = v["device"].as_str() {
                    self.waiting.update(|w| {
                        w.insert(device.to_string(), SwitchWait::NoAnswer);
                    });
                }
            });
        let _ = source
            .add_event_listener_with_callback("no_answer", on_no_answer.as_ref().unchecked_ref());
        on_no_answer.forget();
        // an automation fired or was skipped, or the list changed: fetch it again
        let on_rules = Closure::<dyn FnMut(web_sys::MessageEvent)>::new(move |_| {
            leptos::task::spawn_local(self.fetch_automations());
        });
        for event in ["rule", "rules_changed"] {
            let _ =
                source.add_event_listener_with_callback(event, on_rules.as_ref().unchecked_ref());
        }
        on_rules.forget();
        let on_error = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
            if self.generation.get_untracked() == generation {
                if let Some(Some(s)) = self.source.try_get_value() {
                    s.close();
                }
                self.retry_later(generation);
            }
        });
        source.set_onerror(Some(on_error.as_ref().unchecked_ref()));
        on_error.forget();
        // the stream is really up: the next failure starts from a short wait again
        let on_open = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| self.backoff.set_value(2));
        source.set_onopen(Some(on_open.as_ref().unchecked_ref()));
        on_open.forget();
        self.source.set_value(Some(source));
    }

    /// True when the Hub offers a feature ("switches", "automations").
    pub fn has(self, feature: &str) -> bool {
        self.features.with(|f| f.iter().any(|f| f == feature))
    }

    /// Fetch the automations again (after a change, or a rule fired).
    pub async fn fetch_automations(self) {
        let Some(conn) = self.conn.get_untracked() else {
            return;
        };
        if !self.has("automations") {
            self.automations.set(None);
            return;
        }
        let url = format!("{}/api/automations", conn.address);
        if let Ok((200, text)) = call("GET", &url, Some(&conn.key), None).await
            && let Ok(v) = serde_json::from_str::<AutomationsView>(&text)
        {
            self.automations.set(Some(v));
        }
    }

    /// A change to automations; Ok once the Hub took it (and the list is
    /// fetched again), or the Hub's reason.
    async fn change(self, method: &str, path: &str, body: Option<String>) -> Result<(), String> {
        let conn = self.conn.get_untracked().ok_or(EN_UNREACHABLE)?;
        let url = format!("{}{path}", conn.address);
        let (status, text) = call(method, &url, Some(&conn.key), body)
            .await
            .map_err(|_| EN_UNREACHABLE.to_string())?;
        if !(200..300).contains(&status) {
            return Err(serde_json::from_str::<serde_json::Value>(&text)
                .ok()
                .and_then(|v| v["error"].as_str().map(String::from))
                .unwrap_or_else(|| EN_UNREACHABLE.to_string()));
        }
        self.fetch_automations().await;
        Ok(())
    }

    /// Make (id 0) or change an automation.
    pub async fn save_rule(self, rule: loma_editor::automation::RuleView) -> Result<(), String> {
        let body = serde_json::to_string(&rule).map_err(|e| e.to_string())?;
        if rule.id == 0 {
            self.change("POST", "/api/automations", Some(body)).await
        } else {
            self.change("PUT", &format!("/api/automations/{}", rule.id), Some(body))
                .await
        }
    }

    pub async fn remove_rule(self, id: i64) -> Result<(), String> {
        self.change("DELETE", &format!("/api/automations/{id}"), None)
            .await
    }

    pub async fn pause_rule(self, id: i64, paused: bool) -> Result<(), String> {
        let body = serde_json::json!({ "paused": paused }).to_string();
        self.change("POST", &format!("/api/automations/{id}/pause"), Some(body))
            .await
    }

    pub async fn pause_all(self, paused: bool) -> Result<(), String> {
        let body = serde_json::json!({ "paused": paused }).to_string();
        self.change("POST", "/api/automations/pause-all", Some(body))
            .await
    }

    pub async fn set_place(self, place: loma_editor::automation::PlaceView) -> Result<(), String> {
        let body = serde_json::to_string(&place).map_err(|e| e.to_string())?;
        self.change("PUT", "/api/place", Some(body)).await
    }

    /// True when the Hub can switch devices.
    pub fn can_switch(self) -> bool {
        self.features.with(|f| f.iter().any(|f| f == "switches"))
    }

    /// Switch a device on or off; valves (and "off after") run for `minutes`.
    /// The result arrives on the live stream; meanwhile it shows "Switching…".
    pub fn switch(self, id: String, on: bool, minutes: Option<u32>) {
        let Some(conn) = self.conn.get_untracked() else {
            return;
        };
        self.waiting.update(|w| {
            w.insert(id.clone(), SwitchWait::Switching(on));
        });
        let mut ask = 0;
        self.asks.update_value(|a| {
            ask = a.get(&id).copied().unwrap_or(0) + 1;
            a.insert(id.clone(), ask);
        });
        let mut body = serde_json::json!({ "on": on });
        if let Some(m) = minutes {
            body["minutes"] = m.into();
        }
        let url = format!("{}/api/devices/{id}/switch", conn.address);
        leptos::task::spawn_local(async move {
            let ok = matches!(
                call("POST", &url, Some(&conn.key), Some(body.to_string())).await,
                Ok((202, _))
            );
            if !ok {
                self.waiting.update(|w| {
                    w.insert(id.clone(), SwitchWait::NoAnswer);
                });
            }
            // the Hub says "no answer" after 10 s; in case its message is lost
            let id2 = id.clone();
            set_timeout(
                move || {
                    if self.asks.with_value(|a| a.get(&id2).copied()) != Some(ask) {
                        return; // a newer request has its own timer
                    }
                    self.waiting.update(|w| {
                        if matches!(w.get(&id2), Some(SwitchWait::Switching(_))) {
                            w.insert(id2.clone(), SwitchWait::NoAnswer);
                        }
                    });
                },
                Duration::from_secs(12),
            );
        });
    }

    /// Change a switch's kind or usual run.
    pub fn set_switch(self, id: String, kind: Option<&'static str>, minutes: Option<u32>) {
        let Some(conn) = self.conn.get_untracked() else {
            return;
        };
        self.devices.update(|ds| {
            if let Some(sw) = ds
                .iter_mut()
                .find(|d| d.id == id)
                .and_then(|d| d.switch.as_mut())
            {
                if let Some(k) = kind {
                    sw.kind = k.to_string();
                }
                if let Some(m) = minutes {
                    sw.minutes = m;
                }
            }
        });
        let mut body = serde_json::Map::new();
        if let Some(k) = kind {
            body.insert("kind".into(), k.into());
        }
        if let Some(m) = minutes {
            body.insert("minutes".into(), m.into());
        }
        let url = format!("{}/api/devices/{id}", conn.address);
        leptos::task::spawn_local(async move {
            let _ = call(
                "PATCH",
                &url,
                Some(&conn.key),
                Some(serde_json::Value::Object(body).to_string()),
            )
            .await;
        });
    }

    /// A switch's ons and offs between two times: (unix ms, on, who).
    pub async fn switch_history(self, id: &str, from: i64, to: i64) -> Vec<(i64, bool, String)> {
        let Some(conn) = self.conn.get_untracked() else {
            return Vec::new();
        };
        let url = format!(
            "{}/api/devices/{id}/switch-history?from={from}&to={to}",
            conn.address
        );
        let Ok((200, text)) = call("GET", &url, Some(&conn.key), None).await else {
            return Vec::new();
        };
        serde_json::from_str::<Vec<serde_json::Value>>(&text)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|e| {
                Some((
                    e["at"].as_i64()?,
                    e["on"].as_bool()?,
                    e["who"].as_str()?.to_string(),
                ))
            })
            .collect()
    }

    /// Rename a device or mark it kept or hidden.
    pub fn set_device(self, id: String, name: Option<String>, state: Option<&'static str>) {
        let Some(conn) = self.conn.get_untracked() else {
            return;
        };
        self.devices.update(|ds| {
            if let Some(d) = ds.iter_mut().find(|d| d.id == id) {
                if let Some(n) = &name {
                    d.name = n.clone();
                }
                if let Some(s) = state {
                    d.state = s.to_string();
                }
            }
        });
        let mut body = serde_json::Map::new();
        if let Some(n) = name {
            body.insert("name".into(), n.into());
        }
        if let Some(s) = state {
            body.insert("state".into(), s.into());
        }
        let url = format!("{}/api/devices/{id}", conn.address);
        leptos::task::spawn_local(async move {
            let _ = call(
                "PATCH",
                &url,
                Some(&conn.key),
                Some(serde_json::Value::Object(body).to_string()),
            )
            .await;
        });
    }

    /// Readings of one kind between two times: (unix ms, value).
    pub async fn history(self, device: &str, kind: &str, from: i64, to: i64) -> Vec<(i64, f64)> {
        let Some(conn) = self.conn.get_untracked() else {
            return Vec::new();
        };
        let url = format!(
            "{}/api/devices/{device}/history?kind={kind}&from={from}&to={to}",
            conn.address
        );
        match call("GET", &url, Some(&conn.key), None).await {
            Ok((200, text)) => serde_json::from_str(&text).unwrap_or_default(),
            _ => Vec::new(),
        }
    }

    /// The login devices use to send readings: (server, port, username, password).
    pub async fn device_login(self) -> Option<(String, u16, String, String)> {
        let conn = self.conn.get_untracked()?;
        let (status, text) = call(
            "GET",
            &format!("{}/api/device-login", conn.address),
            Some(&conn.key),
            None,
        )
        .await
        .ok()?;
        if status != 200 {
            return None;
        }
        let v: serde_json::Value = serde_json::from_str(&text).ok()?;
        Some((
            v["host"].as_str()?.to_string(),
            v["port"].as_u64()? as u16,
            v["username"].as_str()?.to_string(),
            v["password"].as_str()?.to_string(),
        ))
    }
}

/// Make the Hub available to the app, connect if this browser is paired,
/// and pair from a `#hub=…&code=…` link (the Hub page's QR code).
pub fn provide_hub() {
    let hub = Hub::new();
    provide_context(hub);
    // a second hand for countdowns
    let _ = set_interval_with_handle(
        move || hub.clock.set(js_sys::Date::now() as i64),
        Duration::from_secs(1),
    );
    if hub.conn.get_untracked().is_some() {
        hub.connect();
    }
    if let Some((address, code)) = pairing_link() {
        clear_hash();
        let current = hub.conn.get_untracked().map(|c| c.address);
        if let Some(current) = current
            && current != clean_address(&address)
        {
            let ask = format!(
                "Connect Loma to the Hub at {}? It replaces your Hub at {current}.",
                clean_address(&address)
            );
            let yes = web_sys::window()
                .and_then(|w| w.confirm_with_message(&ask).ok())
                .unwrap_or(false);
            if !yes {
                hub.open.set(true);
                return;
            }
        }
        hub.open.set(true);
        leptos::task::spawn_local(async move {
            let _ = hub.pair(&address, &code).await;
        });
    }
}

/// `#hub=<address>&code=<code>` in the page address, if present.
fn pairing_link() -> Option<(String, String)> {
    let hash = web_sys::window()?.location().hash().ok()?;
    let mut address = None;
    let mut code = None;
    for part in hash.trim_start_matches('#').split('&') {
        let (k, v) = part.split_once('=')?;
        let v = js_sys::decode_uri_component(v).ok()?.as_string()?;
        match k {
            "hub" => address = Some(v),
            "code" => code = Some(v),
            _ => {}
        }
    }
    Some((address?, code?))
}

fn clear_hash() {
    if let Some(w) = web_sys::window()
        && let Ok(h) = w.history()
    {
        let path = w.location().pathname().unwrap_or_default();
        let _ = h.replace_state_with_url(&JsValue::NULL, "", Some(&path));
    }
}
