//! The Devices card: connect a Hub, see its sensors with their latest
//! readings, keep or hide new ones, add a device, place one on the plan.

use leptos::prelude::*;
use loma_editor::sensors::{ago, default_reading, format_reading, stale};
use loma_editor::state::EditorState;
use loma_editor::strings::EN;
use loma_editor::tools::ToolKind;

use crate::app::now;
use crate::hub::{DeviceView, Hub, HubStatus};
use crate::icons::{Icon, icon};

/// Milliseconds since 1970, as the Hub counts.
pub fn now_ms() -> i64 {
    js_sys::Date::now() as i64
}

#[derive(Clone, Copy, PartialEq)]
enum Brand {
    Shelly,
    Tasmota,
    EspHome,
}

fn brand_steps(b: Brand) -> &'static [&'static str] {
    match b {
        Brand::Shelly => &[
            "Open the device's own page (its address is in the Shelly app, under Device information).",
            "Go to Settings, then MQTT, and turn it on.",
            "Enter the server, port, username and password below, and save. The device restarts.",
        ],
        Brand::Tasmota => &[
            "Open the device's own page, then Configuration, then Configure MQTT.",
            "Enter the server, port, username and password below, and save.",
            "Under Console, type SetOption19 0 so Loma can find it.",
        ],
        Brand::EspHome => &[
            "In your device's ESPHome file, add an mqtt: section with the server, username and password below.",
            "Name each sensor after what it measures: moisture, temperature, humidity, light or rain.",
            "Install the updated file on the device.",
        ],
    }
}

/// "Add a device": the login devices use, and steps for each brand.
#[component]
fn AddDevice() -> impl IntoView {
    let hub = expect_context::<Hub>();
    let open = RwSignal::new(false);
    let brand = RwSignal::new(Brand::Shelly);
    let login = RwSignal::new(None::<(String, u16, String, String)>);
    let load = move || {
        if login.get_untracked().is_none() {
            leptos::task::spawn_local(async move {
                login.set(hub.device_login().await);
            });
        }
    };
    let tab = move |b: Brand, label: &'static str| {
        view! {
            <button role="tab" aria-selected=move || (brand.get() == b).to_string()
                on:click=move |_| brand.set(b)>{label}</button>
        }
    };
    view! {
        <details class="add-device" on:toggle=move |_| { open.update(|o| *o = !*o); load(); }>
            <summary>{EN.add_device}</summary>
            <div class="brand-tabs" role="tablist">
                {tab(Brand::Shelly, "Shelly")}
                {tab(Brand::Tasmota, "Tasmota")}
                {tab(Brand::EspHome, "ESPHome")}
            </div>
            <ol class="brand-steps">
                {move || brand_steps(brand.get()).iter().map(|s| view! { <li>{*s}</li> }).collect_view()}
            </ol>
            <h3>{EN.device_login}</h3>
            {move || match login.get() {
                Some((host, port, user, pass)) => view! {
                    <dl class="device-login">
                        <dt>{EN.server}</dt><dd>{host}</dd>
                        <dt>{EN.port}</dt><dd>{port.to_string()}</dd>
                        <dt>{EN.username}</dt><dd>{user}</dd>
                        <dt>{EN.password}</dt><dd>{pass}</dd>
                    </dl>
                }
                .into_any(),
                None => view! { <p class="muted">{EN.hub_connecting}</p> }.into_any(),
            }}
        </details>
    }
}

/// One device: name (renamable), readings, New with Keep/Hide, Place on plan.
fn device_row(d: DeviceView, units: Memo<loma_core::units::UnitSystem>) -> impl IntoView {
    let hub = expect_context::<Hub>();
    let state = expect_context::<RwSignal<EditorState>>();
    let id = d.id.clone();
    let is_new = d.state == "new";
    let hidden = d.state == "hidden";
    let readings: Vec<String> =
        d.readings
            .iter()
            .chain(d.last.iter().map(|l| &l.0))
            .fold(Vec::new(), |mut v, k| {
                if !v.contains(k) {
                    v.push(k.clone());
                }
                v
            });
    let values = {
        let d = d.clone();
        let readings = readings.clone();
        move || {
            readings
                .iter()
                .filter_map(|k| d.value(k).map(|(v, _)| format_reading(k, v, units.get())))
                .collect::<Vec<_>>()
                .join(" · ")
        }
    };
    let seen = d.last_at();
    let when = move || match seen {
        Some(at) if stale(at, now_ms()) => EN.last_seen.replace("{}", &ago(at, now_ms())),
        Some(at) => ago(at, now_ms()),
        None => String::new(),
    };
    let rename = {
        let (id, name) = (id.clone(), d.name.clone());
        move |e: leptos::ev::Event| {
            let v = event_target_value(&e);
            if !v.trim().is_empty() && v != name {
                hub.set_device(id.clone(), Some(v.trim().to_string()), None);
            }
        }
    };
    let (keep_id, hide_id, show_id, place_id) = (id.clone(), id.clone(), id.clone(), id.clone());
    let place_name = d.name.clone();
    let place_reading = default_reading(&readings);
    view! {
        <li class="device" class:hidden=hidden>
            <div class="device-head">
                <input class="device-name" type="text" aria-label=EN.rename prop:value=d.name.clone()
                    on:change=rename />
                {is_new.then(|| view! { <span class="device-new">{EN.device_new}</span> })}
            </div>
            <div class="device-values">{values}</div>
            <div class="device-meta">
                <span>{d.model.clone()}</span>
                <span>{when}</span>
            </div>
            {(!hidden && d.switch.is_some()).then(|| view! { <SwitchControls device=id.clone() /> })}
            <div class="device-actions">
                {is_new.then(|| view! {
                    <button class="chip" on:click=move |_| hub.set_device(keep_id.clone(), None, Some("kept"))>{EN.device_keep}</button>
                })}
                {(!hidden).then(|| view! {
                    <button class="chip" on:click=move |_| hub.set_device(hide_id.clone(), None, Some("hidden"))>{EN.device_hide}</button>
                })}
                {hidden.then(|| view! {
                    <button class="chip" on:click=move |_| hub.set_device(show_id.clone(), None, Some("kept"))>{EN.device_show}</button>
                })}
                {(!hidden).then(|| view! {
                    <button class="chip place" on:click=move |_| {
                        let device = place_id.clone();
                        let reading = place_reading.clone();
                        let name = place_name.clone();
                        state.update(|s| s.switch_tool(ToolKind::PlaceSensor { device, name, reading }, now()));
                    }>{EN.place_on_plan}</button>
                })}
            </div>
        </li>
    }
}

/// The card itself.
#[component]
pub fn DevicesCard() -> impl IntoView {
    let hub = expect_context::<Hub>();
    let state = expect_context::<RwSignal<EditorState>>();
    let units = Memo::new(move |_| state.with(|s| s.doc().units));
    let address = RwSignal::new(String::new());
    let code = RwSignal::new(String::new());
    let error = RwSignal::new(None::<&'static str>);
    let busy = RwSignal::new(false);
    let show_hidden = RwSignal::new(false);
    let connect = move || {
        busy.set(true);
        error.set(None);
        let (a, c) = (address.get_untracked(), code.get_untracked());
        leptos::task::spawn_local(async move {
            if let Err(e) = hub.pair(&a, &c).await {
                error.set(Some(e));
            }
            busy.set(false);
        });
    };
    let status_line = move || {
        let (text, class) = match hub.status.get() {
            HubStatus::Connected => (EN.hub_connected, "ok"),
            HubStatus::Connecting => (EN.hub_connecting, "wait"),
            HubStatus::Unreachable => (EN.hub_unreachable, "bad"),
            HubStatus::NotConnected => (EN.hub_not_connected, "wait"),
        };
        view! { <p class=format!("hub-status {class}")><span class="dot"></span>{text}</p> }
    };
    let connected = move || hub.conn.with(Option::is_some);
    let list = move || {
        let all = hub.devices.get();
        let shown: Vec<DeviceView> = all
            .iter()
            .filter(|d| d.state != "hidden")
            .cloned()
            .collect();
        let hidden: Vec<DeviceView> = all
            .iter()
            .filter(|d| d.state == "hidden")
            .cloned()
            .collect();
        let rows = if shown.is_empty() {
            view! { <p class="muted">{EN.no_devices}</p> }.into_any()
        } else {
            view! { <ul class="devices">{shown.into_iter().map(|d| device_row(d, units)).collect_view()}</ul> }
                .into_any()
        };
        let n = hidden.len();
        let hidden_view = (n > 0).then(|| {
            view! {
                <button class="hidden-toggle" on:click=move |_| show_hidden.update(|v| *v = !*v)>
                    {format!("{} ({n})", EN.hidden_devices)}
                </button>
                <Show when=move || show_hidden.get()>
                    <ul class="devices">{hidden.clone().into_iter().map(|d| device_row(d, units)).collect_view()}</ul>
                </Show>
            }
        });
        view! { {rows}{hidden_view} }
    };
    view! {
        <Show when=move || hub.open.get()>
            <section class="card list-card devices-card" aria-label=EN.devices>
                <header class="trace-head">
                    <h2>{EN.devices}</h2>
                    <button class="icon-btn" aria-label=EN.close on:click=move |_| hub.open.set(false)>
                        {icon(Icon::Close)}
                    </button>
                </header>
                <div class="list-body">
                    <Show when=connected fallback=move || view! {
                        <p class="muted">{EN.hub_intro}</p>
                        <form class="connect-hub" on:submit=move |e: leptos::ev::SubmitEvent| { e.prevent_default(); connect(); }>
                            <h3>{EN.connect_hub}</h3>
                            <label>
                                <span>{EN.hub_address}</span>
                                <input type="url" inputmode="url" placeholder="https://loma-hub.…ts.net"
                                    prop:value=move || address.get()
                                    on:input=move |e| address.set(event_target_value(&e)) />
                            </label>
                            <label>
                                <span>{EN.pairing_code}</span>
                                <input type="text" inputmode="numeric" maxlength="6" placeholder="123456"
                                    prop:value=move || code.get()
                                    on:input=move |e| code.set(event_target_value(&e)) />
                            </label>
                            {move || error.get().map(|m| view! { <p class="error" role="alert">{m}</p> })}
                            <button class="trace-primary" type="submit" disabled=move || busy.get()>{EN.connect}</button>
                            <a class="hub-guide" href="hub/" target="_blank" rel="noopener">{EN.hub_setup_link}</a>
                        </form>
                    }>
                        {status_line}
                        <Show when=move || hub.status.get() == HubStatus::Unreachable>
                            <p class="muted">{EN.hub_unreachable_hint}</p>
                        </Show>
                        {list}
                        <crate::automations::AutomationsSection />
                        <AddDevice />
                        <button class="text-link" on:click=move |_| hub.disconnect()>{EN.hub_disconnect}</button>
                    </Show>
                </div>
            </section>
        </Show>
    }
}

/// The least time between two requests for the same chart.
const CHART_REST_MS: i32 = 3_000;

/// Hours shown in the chart.
#[derive(Clone, Copy, PartialEq)]
enum Span {
    Day,
    Week,
}

/// One reading's line in the chart: path data in a 300×90 box, and its range.
fn chart_line(points: &[(i64, f64)], from: i64, to: i64) -> Option<(String, f64, f64)> {
    if points.is_empty() {
        return None;
    }
    let lo = points.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
    let hi = points.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max);
    let span = (hi - lo).max(1e-9);
    let mut d = String::new();
    for (i, (t, v)) in points.iter().enumerate() {
        let x = (t - from) as f64 / (to - from).max(1) as f64 * 300.0;
        let y = 86.0 - (v - lo) / span * 80.0;
        d.push_str(&format!("{}{x:.1},{y:.1}", if i == 0 { "M" } else { "L" }));
    }
    Some((d, lo, hi))
}

/// The selected sensor: which reading its pin shows, relinking a sensor the
/// Hub doesn't know, and the last day or week of readings.
#[component]
pub fn SensorPanel(object: loma_core::model::Object) -> impl IntoView {
    use loma_core::model::ObjectKind;
    use loma_editor::sensors::{relinked, with_reading};
    let hub = expect_context::<Hub>();
    let state = expect_context::<RwSignal<EditorState>>();
    let units = Memo::new(move |_| state.with(|s| s.doc().units));
    let ObjectKind::Sensor {
        device, reading, ..
    } = object.kind.clone()
    else {
        return ().into_any();
    };
    let dev = {
        let device = device.clone();
        Memo::new(move |_| {
            hub.devices
                .with(|ds| ds.iter().find(|d| d.id == device).cloned())
        })
    };
    let connected = move || hub.conn.with(Option::is_some);
    let span = RwSignal::new(Span::Day);
    // (reading, points) for the chart
    let series = RwSignal::new(Vec::<(String, Vec<(i64, f64)>)>::new());
    // which request may draw; one at a time, and what came in meanwhile
    let chart_asked = StoredValue::new(0u64);
    let chart_busy = StoredValue::new(false);
    let chart_again = StoredValue::new(false);
    let last_seen = Memo::new(move |_| dev.with(|d| d.as_ref().and_then(DeviceView::last_at)));
    {
        let device = device.clone();
        Effect::new(move |before: Option<Span>| {
            let span = span.get();
            // read, not only tracked: a memo nobody reads never updates
            let _ = last_seen.get();
            // Readings can come faster than answers: the request under way
            // finishes and is drawn, then one more asks for what's new.
            if before == Some(span) && chart_busy.get_value() {
                chart_again.set_value(true);
                return span;
            }
            let device = device.clone();
            let n = chart_asked.get_value() + 1;
            chart_asked.set_value(n);
            chart_busy.set_value(true);
            leptos::task::spawn_local(async move {
                loop {
                    chart_again.try_update_value(|a| *a = false);
                    let kinds: Vec<String> = dev
                        .try_with_untracked(|d| {
                            d.as_ref()
                                .map(|d| {
                                    let shown = d.readings.iter().filter(|k| *k != "battery");
                                    shown.cloned().collect()
                                })
                                .unwrap_or_default()
                        })
                        .unwrap_or_default();
                    let nothing = kinds.is_empty();
                    let to = now_ms();
                    let from = to
                        - if span == Span::Day {
                            86_400_000
                        } else {
                            7 * 86_400_000
                        };
                    let mut out = Vec::new();
                    for k in kinds {
                        let pts = hub.history(&device, &k, from, to).await;
                        out.push((k, pts));
                    }
                    // another span was chosen, or the panel is gone
                    if chart_asked.try_get_value() != Some(n) {
                        return;
                    }
                    series.set(out);
                    if !nothing {
                        crate::sunmap::sleep(CHART_REST_MS).await;
                    }
                    if chart_asked.try_get_value() != Some(n) {
                        return;
                    }
                    if chart_again.try_get_value() != Some(true) {
                        chart_busy.set_value(false);
                        return;
                    }
                }
            });
            span
        });
    }
    let shows = {
        let (obj, reading) = (object.clone(), reading.clone());
        move || {
            dev.get().map(|d| {
                let current = reading.clone().or_else(|| default_reading(&d.readings));
                let obj = obj.clone();
                let options = d
                    .readings
                    .iter()
                    .map(|k| {
                        let label = d
                            .value(k)
                            .map(|(v, _)| format!("{k}: {}", format_reading(k, v, units.get())))
                            .unwrap_or_else(|| k.clone());
                        view! { <option value=k.clone() selected=current.as_deref() == Some(k.as_str())>{label}</option> }
                    })
                    .collect_view();
                view! {
                    <div class="field wide">
                        <label for="field-reading">{EN.field_reading}</label>
                        <select id="field-reading" on:change=move |e| {
                            let k = event_target_value(&e);
                            let after = with_reading(&obj, &k);
                            state.update(|s| { let _ = s.replace_object(after, now()); });
                        }>{options}</select>
                    </div>
                }
            })
        }
    };
    let missing = {
        let obj = object.clone();
        move || {
            (connected() && hub.status.get() == HubStatus::Connected && dev.with(Option::is_none))
                .then(|| {
                    let obj = obj.clone();
                    let options = hub
                        .devices
                        .get()
                        .into_iter()
                        .filter(|d| d.state != "hidden")
                        .map(|d| view! { <option value=d.id.clone()>{d.name.clone()}</option> })
                        .collect_view();
                    view! {
                        <p class="room-open" role="status">{EN.not_on_hub}</p>
                        <div class="field wide">
                            <label for="field-link">{EN.link_device}</label>
                            <select id="field-link" on:change=move |e| {
                                let id = event_target_value(&e);
                                if !id.is_empty() {
                                    let after = relinked(&obj, &id);
                                    state.update(|s| { let _ = s.replace_object(after, now()); });
                                }
                            }>
                                <option value="">"–"</option>
                                {options}
                            </select>
                        </div>
                    }
                })
        }
    };
    let battery = move || {
        dev.get()
            .and_then(|d| d.value("battery"))
            .map(|(v, _)| view! { <p class="muted">{format!("Battery {}", format_reading("battery", v, units.get()))}</p> })
    };
    let chart = move || {
        let to = now_ms();
        let from = to
            - if span.get() == Span::Day {
                86_400_000
            } else {
                7 * 86_400_000
            };
        series
            .get()
            .into_iter()
            .filter_map(|(k, pts)| {
                let (d, lo, hi) = chart_line(&pts, from, to)?;
                let u = units.get();
                Some(view! {
                    <figure class="sensor-chart">
                        <figcaption>
                            <span>{k.clone()}</span>
                            <span class="muted">{format!("{} – {}", format_reading(&k, lo, u), format_reading(&k, hi, u))}</span>
                        </figcaption>
                        <svg viewBox="0 0 300 90" preserveAspectRatio="none" aria-hidden="true">
                            <path d=d class="chart-line" vector-effect="non-scaling-stroke" />
                        </svg>
                    </figure>
                })
            })
            .collect_view()
    };
    let tab = move |s: Span, label: &'static str| {
        view! { <button role="tab" aria-selected=move || (span.get() == s).to_string() on:click=move |_| span.set(s)>{label}</button> }
    };
    let is_switch =
        Memo::new(move |_| dev.with(|d| d.as_ref().is_some_and(|d| d.switch.is_some())));
    // a valve or light with nothing to read has no "Shows" choice or chart
    let has_readings =
        Memo::new(move |_| dev.with(|d| d.as_ref().is_some_and(|d| !d.readings.is_empty())));
    let switch_part = {
        let device = device.clone();
        move || {
            is_switch.get().then(|| {
                let d = device.clone();
                view! {
                    <SwitchControls device=d.clone() settings=true />
                    <crate::automations::SwitchAutomations device=d.clone() />
                    <SwitchHistory device=d />
                }
            })
        }
    };
    view! {
        {switch_part}
        <Show when=move || has_readings.get()>
            <div class="tiles">{shows.clone()}</div>
        </Show>
        {missing}
        <Show when=move || has_readings.get()>
            <div class="brand-tabs sensor-span" role="tablist">
                {tab(Span::Day, EN.last_24h)}
                {tab(Span::Week, EN.last_7d)}
            </div>
            {chart}
            {battery}
        </Show>
    }
    .into_any()
}

fn kind_label(kind: &str) -> &'static str {
    match kind {
        "valve" => EN.sw_valve,
        "plug" => EN.sw_plug,
        "light" => EN.sw_light,
        _ => EN.sw_other,
    }
}

/// On / off for one switch: valves water for a chosen time, others switch on
/// (optionally off after a time). Shows the device's real state, "Switching…"
/// while waiting, "No answer" or "Couldn't switch off", and the time left.
#[component]
pub fn SwitchControls(device: String, #[prop(optional)] settings: bool) -> impl IntoView {
    use crate::hub::SwitchWait;
    use loma_editor::sensors::{RUN_CHOICES, countdown};
    let hub = expect_context::<Hub>();
    let sw = {
        let device = device.clone();
        Memo::new(move |_| {
            hub.devices.with(|ds| {
                ds.iter()
                    .find(|d| d.id == device)
                    .and_then(|d| d.switch.clone())
            })
        })
    };
    let waiting = {
        let device = device.clone();
        Memo::new(move |_| hub.waiting.with(|w| w.get(&device).copied()))
    };
    let off_after = RwSignal::new(None::<u32>);
    let status = move || {
        let Some(s) = sw.get() else {
            return String::new();
        };
        match waiting.get() {
            Some(SwitchWait::Switching(_)) => return EN.sw_switching.to_string(),
            Some(SwitchWait::NoAnswer) => return EN.sw_no_answer.to_string(),
            None => {}
        }
        match (s.state.as_str(), s.run_ends) {
            ("failed", _) => EN.sw_failed.to_string(),
            ("on", Some(ends)) => format!("{} · {}", EN.sw_on, countdown(ends, hub.clock.get())),
            ("on", None) => EN.sw_on.to_string(),
            ("off", _) => EN.sw_off.to_string(),
            _ => EN.sw_unknown.to_string(),
        }
    };
    let status_class = move || {
        let state = sw.with(|s| s.as_ref().map(|s| s.state.clone()).unwrap_or_default());
        match (waiting.get(), state.as_str()) {
            (Some(SwitchWait::NoAnswer), _) | (_, "failed") => "switch-status bad",
            (Some(SwitchWait::Switching(_)), _) => "switch-status wait",
            (_, "on") => "switch-status on",
            _ => "switch-status",
        }
    };
    let busy = move || matches!(waiting.get(), Some(SwitchWait::Switching(_)));
    let buttons = {
        let device = device.clone();
        move || {
            let Some(s) = sw.get() else {
                return ().into_any();
            };
            let off = {
                let d = device.clone();
                view! { <button class="chip" disabled=busy on:click=move |_| hub.switch(d.clone(), false, None)>{EN.sw_off}</button> }
            };
            if s.kind == "valve" {
                let usual = s.minutes;
                let runs = RUN_CHOICES
                    .iter()
                    .map(|m| {
                        let (d, m) = (device.clone(), *m);
                        view! {
                            <button class="chip run" class:usual=m == usual disabled=busy
                                on:click=move |_| hub.switch(d.clone(), true, Some(m))>
                                {EN.sw_minutes.replace("{}", &m.to_string())}
                            </button>
                        }
                    })
                    .collect_view();
                view! {
                    <div class="switch-row"><span class="switch-label">{EN.sw_water_for.replace(" {} min", "")}</span>{runs}</div>
                    <div class="switch-row">{off}</div>
                }
                .into_any()
            } else {
                let d = device.clone();
                let choices = RUN_CHOICES
                    .iter()
                    .map(|m| view! { <option value=m.to_string()>{EN.sw_minutes.replace("{}", &m.to_string())}</option> })
                    .collect_view();
                view! {
                    <div class="switch-row">
                        <button class="chip on" disabled=busy on:click=move |_| hub.switch(d.clone(), true, off_after.get_untracked())>{EN.sw_on}</button>
                        {off}
                        <label class="off-after">
                            <span>{EN.sw_off_after}</span>
                            <select on:change=move |e| off_after.set(event_target_value(&e).parse().ok())>
                                <option value="">{EN.sw_never}</option>
                                {choices}
                            </select>
                        </label>
                    </div>
                }
                .into_any()
            }
        }
    };
    let settings_view = {
        let device = device.clone();
        move || {
            if !settings {
                return ().into_any();
            }
            let Some(s) = sw.get() else {
                return ().into_any();
            };
            let kinds = ["valve", "plug", "light", "other"]
                .iter()
                .map(|k| view! { <option value=*k selected=s.kind == *k>{kind_label(k)}</option> })
                .collect_view();
            let (dk, dm) = (device.clone(), device.clone());
            let usual = (s.kind == "valve").then(|| {
                let opts = RUN_CHOICES
                    .iter()
                    .map(|m| view! { <option value=m.to_string() selected=*m == s.minutes>{EN.sw_minutes.replace("{}", &m.to_string())}</option> })
                    .collect_view();
                view! {
                    <label><span>{EN.sw_default_run}</span>
                        <select on:change=move |e| {
                            if let Ok(m) = event_target_value(&e).parse() {
                                hub.set_switch(dm.clone(), None, Some(m));
                            }
                        }>{opts}</select>
                    </label>
                }
            });
            view! {
                <div class="switch-settings">
                    <label><span>{EN.sw_kind}</span>
                        <select on:change=move |e| {
                            let k = match event_target_value(&e).as_str() {
                                "valve" => "valve",
                                "plug" => "plug",
                                "light" => "light",
                                _ => "other",
                            };
                            hub.set_switch(dk.clone(), Some(k), None);
                        }>{kinds}</select>
                    </label>
                    {usual}
                </div>
            }
            .into_any()
        }
    };
    let buttons = StoredValue::new_local(buttons);
    let settings_view = StoredValue::new_local(settings_view);
    view! {
        <Show when=move || sw.with(Option::is_some)>
            <Show when=move || hub.can_switch() fallback=|| view! { <p class="muted">{EN.sw_update_hub}</p> }>
                <div class="switch-controls">
                    <p class=status_class>{status}</p>
                    {move || buttons.with_value(|b| b())}
                    {move || settings_view.with_value(|b| b())}
                </div>
            </Show>
        </Show>
    }
}

/// The last 7 days of a switch's ons and offs.
#[component]
pub fn SwitchHistory(device: String) -> impl IntoView {
    let hub = expect_context::<Hub>();
    let rows = RwSignal::new(Vec::<(i64, bool, String)>::new());
    let changed = {
        let device = device.clone();
        Memo::new(move |_| {
            hub.devices.with(|ds| {
                ds.iter()
                    .find(|d| d.id == device)
                    .and_then(|d| d.switch.as_ref().map(|s| (s.state.clone(), s.run_ends)))
            })
        })
    };
    // replies can come back out of order: only the newest request's is used
    let asked = StoredValue::new(0u64);
    Effect::new(move |_| {
        // read, not only tracked: a memo nobody reads never updates
        changed.with(|_| ());
        let device = device.clone();
        let n = asked.get_value() + 1;
        asked.set_value(n);
        leptos::task::spawn_local(async move {
            let to = now_ms();
            let mut h = hub.switch_history(&device, to - 7 * 86_400_000, to).await;
            if asked.try_get_value() == Some(n) {
                h.reverse();
                rows.set(h);
            }
        });
    });
    let who = |w: &str| match w {
        "timer" => EN.sw_by_timer.to_string(),
        "device" => EN.sw_by_device.to_string(),
        "restart" => EN.sw_by_restart.to_string(),
        "removed" => EN.sw_by_removed.to_string(),
        w => w.to_string(),
    };
    let list = move || {
        let r = rows.get();
        if r.is_empty() {
            return view! { <p class="muted">{EN.sw_no_history}</p> }.into_any();
        }
        r.into_iter()
            .take(30)
            .map(|(at, on, w)| {
                let when = js_sys::Date::new(&wasm_bindgen::JsValue::from_f64(at as f64));
                let time = String::from(when.to_locale_string("default", &wasm_bindgen::JsValue::UNDEFINED));
                view! {
                    <li><span class=if on { "on" } else { "off" }>{if on { EN.sw_on } else { EN.sw_off }}</span>
                        <span>{who(&w)}</span><span class="muted">{time}</span></li>
                }
            })
            .collect_view()
            .into_any()
    };
    view! {
        <h3 class="switch-history-title">{EN.sw_history}</h3>
        <ul class="switch-history">{list}</ul>
    }
}
