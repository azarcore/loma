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
                        <AddDevice />
                        <button class="text-link" on:click=move |_| hub.disconnect()>{EN.hub_disconnect}</button>
                    </Show>
                </div>
            </section>
        </Show>
    }
}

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
    let last_seen = Memo::new(move |_| dev.with(|d| d.as_ref().and_then(DeviceView::last_at)));
    {
        let device = device.clone();
        Effect::new(move |_| {
            let span = span.get();
            last_seen.track();
            let kinds: Vec<String> = dev.with_untracked(|d| {
                d.as_ref()
                    .map(|d| {
                        d.readings
                            .iter()
                            .filter(|k| *k != "battery")
                            .cloned()
                            .collect()
                    })
                    .unwrap_or_default()
            });
            let device = device.clone();
            leptos::task::spawn_local(async move {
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
                series.set(out);
            });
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
    view! {
        <div class="tiles">{shows}</div>
        {missing}
        <Show when=move || dev.with(Option::is_some)>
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
