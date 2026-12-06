//! Automations on the Loma Hub: the list (in the Devices card), the editor,
//! and a placed switch's own automations.

use leptos::prelude::*;
use loma_editor::automation::{
    ActionView, DAYS, PlaceView, RuleView, UntilView, WhenView, describe_action, describe_when, hm,
    parse_times, place_differs,
};
use loma_editor::sensors::RUN_CHOICES;
use loma_editor::state::EditorState;
use loma_editor::strings::EN;
use wasm_bindgen::JsCast;

use crate::hub::Hub;

/// A moment's date, time and weekday in a time zone (the device's when
/// None or unknown): ("2026-12-06", "6:00", "Sat").
fn in_zone(ms: i64, zone: Option<&str>) -> (String, String, String) {
    let d = js_sys::Date::new(&(ms as f64).into());
    let fmt = |locale: &str, fields: &[(&str, &str)]| {
        let o = js_sys::Object::new();
        for (k, v) in fields {
            let _ = js_sys::Reflect::set(&o, &(*k).into(), &(*v).into());
        }
        if let Some(z) = zone {
            let _ = js_sys::Reflect::set(&o, &"timeZone".into(), &z.into());
        }
        // an unknown zone throws: fall back to the device's
        let call = |o: &js_sys::Object| {
            js_sys::Reflect::get(&d, &"toLocaleString".into())
                .ok()
                .and_then(|f| f.dyn_into::<js_sys::Function>().ok())
                .and_then(|f| f.call2(&d, &locale.into(), o).ok())
                .and_then(|v| v.as_string())
        };
        call(&o)
            .or_else(|| {
                let _ = js_sys::Reflect::delete_property(&o, &"timeZone".into());
                call(&o)
            })
            .unwrap_or_default()
    };
    (
        fmt(
            "en-CA",
            &[
                ("year", "numeric"),
                ("month", "2-digit"),
                ("day", "2-digit"),
            ],
        ),
        fmt(
            "en-GB",
            &[
                ("hour", "numeric"),
                ("minute", "2-digit"),
                ("hourCycle", "h23"),
            ],
        )
        .trim_start_matches('0')
        .to_string(),
        fmt("en-GB", &[("weekday", "short")]),
    )
}

/// "today 6:00", "tomorrow 6:00", "Sat 6:00", in the garden's time zone.
fn when_label(ms: i64, now: i64, zone: Option<&str>) -> String {
    let (day, t, wd) = in_zone(ms, zone);
    let t = if t.starts_with(':') {
        format!("0{t}")
    } else {
        t
    };
    if day == in_zone(now, zone).0 {
        format!("today {t}")
    } else if day == in_zone(now + 86_400_000, zone).0 {
        format!("tomorrow {t}")
    } else {
        format!("{wd} {t}")
    }
}

/// The kind of a switch on the Hub ("valve", "light", …).
fn switch_kind(hub: Hub, id: &str) -> String {
    hub.devices.with(|ds| {
        ds.iter()
            .find(|d| d.id == id)
            .and_then(|d| d.switch.as_ref().map(|s| s.kind.clone()))
            .unwrap_or_default()
    })
}

fn device_name(hub: Hub, id: &str) -> String {
    hub.devices.with(|ds| {
        ds.iter()
            .find(|d| d.id == id)
            .map(|d| d.name.clone())
            .unwrap_or_else(|| id.to_string())
    })
}

/// A rule's status: why it's paused, or when it next runs / last ran.
fn status(r: &RuleView, now: i64, zone: Option<&str>) -> String {
    use loma_editor::automation::OutcomeView;
    if r.paused {
        return match &r.paused_reason {
            Some(why) => format!("{}: {why}", EN.auto_paused),
            None => EN.auto_paused.to_string(),
        };
    }
    let mut parts = Vec::new();
    if let Some(n) = r.next {
        parts.push(EN.auto_next.replace("{}", &when_label(n, now, zone)));
    }
    if let Some(l) = &r.last {
        parts.push(match &l.outcome {
            OutcomeView::Switched => EN.auto_last_ran.replace("{}", &when_label(l.at, now, zone)),
            OutcomeView::Skipped { reason } => EN
                .auto_last_skipped
                .replacen("{}", &when_label(l.at, now, zone), 1)
                .replacen("{}", reason, 1),
        });
    }
    parts.join(" · ")
}

fn new_rule(hub: Hub) -> RuleView {
    let switch = hub.devices.with(|ds| {
        ds.iter()
            .find(|d| d.switch.is_some() && d.state != "hidden")
            .map(|d| d.id.clone())
            .unwrap_or_default()
    });
    let valve = switch_kind(hub, &switch) == "valve";
    RuleView {
        id: 0,
        name: String::new(),
        switch,
        when: WhenView::Time {
            times: vec![(6, 0)],
            days: vec![],
        },
        action: ActionView::On {
            until: valve.then_some(UntilView::Minutes { minutes: 10 }),
        },
        paused: false,
        paused_reason: None,
        next: None,
        last: None,
    }
}

/// The Hub's automations, inside the Devices card.
#[component]
pub fn AutomationsSection() -> impl IntoView {
    let hub = expect_context::<Hub>();
    let state = expect_context::<RwSignal<EditorState>>();
    let units = Memo::new(move |_| state.with(|s| s.doc().units));
    let design_place = Memo::new(move |_| {
        state.with(|s| {
            let d = s.doc();
            (d.time_zone.clone(), d.location)
        })
    });
    let error = RwSignal::new(None::<String>);
    let run = move |f: std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), String>>>>| {
        leptos::task::spawn_local(async move {
            error.set(f.await.err());
        });
    };
    let older = move || hub.has("switches") && !hub.has("automations");
    let place_line = move || {
        let a = hub.automations.get()?;
        let (zone, loc) = design_place.get();
        let text = match &a.place.time_zone {
            Some(z) => EN.auto_garden_time.replace("{}", z),
            None => EN.auto_no_place.to_string(),
        };
        let offer = place_differs(&a.place, zone.as_deref(), loc).then(|| {
            let place = PlaceView {
                time_zone: zone.clone(),
                location: loc,
            };
            view! {
                <button class="text-link" on:click=move |_| run(Box::pin(hub.set_place(place.clone())))>
                    {EN.auto_use_design}
                </button>
            }
        });
        Some(view! { <p class="muted auto-place">{text}</p>{offer} })
    };
    let rows = move || {
        let a = hub.automations.get().unwrap_or_default();
        if a.rules.is_empty() {
            return view! { <p class="muted">{EN.auto_none}</p> }.into_any();
        }
        let now = hub.clock.get();
        let u = units.get();
        // the Hub's times are the garden's (UTC until its place is set)
        let zone = a.place.time_zone.clone().unwrap_or_else(|| "UTC".into());
        a.rules
            .into_iter()
            .map(|r| {
                let kind = switch_kind(hub, &r.switch);
                let what = format!(
                    "{} · {} · {}",
                    device_name(hub, &r.switch),
                    describe_when(&r.when, u),
                    describe_action(&r.action, &kind)
                );
                let line = status(&r, now, Some(&zone));
                let (id, paused) = (r.id, r.paused);
                let edit = r.clone();
                view! {
                    <li class="auto-row" class:paused=paused>
                        <div class="auto-text">
                            <strong>{r.name.clone()}</strong>
                            <span>{what}</span>
                            <span class="muted">{line}</span>
                        </div>
                        <div class="auto-actions">
                            <button class="chip" on:click=move |_| run(Box::pin(hub.pause_rule(id, !paused)))>
                                {if paused { EN.auto_resume } else { EN.auto_pause }}
                            </button>
                            <button class="chip" on:click=move |_| hub.editing.set(Some(edit.clone()))>
                                {EN.auto_edit}
                            </button>
                        </div>
                    </li>
                }
            })
            .collect_view()
            .into_any()
    };
    let paused_all = move || {
        hub.automations
            .with(|a| a.as_ref().is_some_and(|a| a.paused_all))
    };
    let clock_held = move || {
        hub.automations
            .with(|a| a.as_ref().is_some_and(|a| !a.clock_ok))
    };
    view! {
        <Show when=older>
            <p class="muted">{EN.auto_update_hub}</p>
        </Show>
        <Show when=move || hub.automations.with(Option::is_some)>
            <section class="automations" aria-label=EN.auto_title>
                <header class="auto-head">
                    <h3>{EN.auto_title}</h3>
                    <button class="chip" on:click=move |_| hub.editing.set(Some(new_rule(hub)))>{EN.auto_new}</button>
                </header>
                <Show when=clock_held>
                    <p class="auto-banner" role="status">{EN.auto_clock}</p>
                </Show>
                <Show when=paused_all>
                    <p class="auto-banner" role="status">{EN.auto_all_paused}</p>
                </Show>
                {place_line}
                {move || error.get().map(|e| view! { <p class="error" role="alert">{e}</p> })}
                <Show when=move || hub.editing.with(Option::is_some)>
                    <RuleEditor />
                </Show>
                <ul class="auto-list">{rows}</ul>
                <button class="text-link" on:click=move |_| run(Box::pin(hub.pause_all(!paused_all())))>
                    {move || if paused_all() { EN.auto_resume_all } else { EN.auto_pause_all }}
                </button>
            </section>
        </Show>
    }
}

/// Make or change one automation (the rule in `hub.editing`).
#[component]
fn RuleEditor() -> impl IntoView {
    let hub = expect_context::<Hub>();
    let start = hub.editing.get_untracked().unwrap_or_else(|| new_rule(hub));
    let id = start.id;
    let name = RwSignal::new(start.name.clone());
    let switch = RwSignal::new(start.switch.clone());
    // when
    let mode = RwSignal::new(match start.when {
        WhenView::Time { .. } => "time",
        WhenView::Sensor { .. } => "sensor",
        WhenView::Sun { .. } => "sun",
    });
    let (mut times0, mut days0) = (vec![(6, 0)], vec![]);
    let (mut dev0, mut kind0, mut below0, mut level0, mut rest0, mut hours0) = (
        String::new(),
        "moisture".to_string(),
        true,
        30.0,
        6u32,
        None,
    );
    let (mut event0, mut offset0) = ("sunset".to_string(), 0i32);
    match &start.when {
        WhenView::Time { times, days } => (times0, days0) = (times.clone(), days.clone()),
        WhenView::Sensor {
            device,
            kind,
            below,
            level,
            rest_h,
            hours,
        } => {
            (dev0, kind0, below0, level0, rest0, hours0) = (
                device.clone(),
                kind.clone(),
                *below,
                *level,
                *rest_h,
                *hours,
            )
        }
        WhenView::Sun { event, offset_min } => (event0, offset0) = (event.clone(), *offset_min),
    }
    let times = RwSignal::new(times0.iter().map(|t| hm(*t)).collect::<Vec<_>>().join(", "));
    let days = RwSignal::new(days0);
    let sensor = RwSignal::new(dev0);
    let reading = RwSignal::new(kind0);
    let below = RwSignal::new(below0);
    let level = RwSignal::new(level0.to_string());
    let rest = RwSignal::new(rest0.to_string());
    let hours_on = RwSignal::new(hours0.is_some());
    let hours_from = RwSignal::new(hm(hours0.map_or((5, 0), |h| h.0)));
    let hours_to = RwSignal::new(hm(hours0.map_or((9, 0), |h| h.1)));
    let event = RwSignal::new(event0);
    let offset = RwSignal::new(offset0.to_string());
    // do
    let (mut act0, mut minutes0, mut until_at0, mut until_event0) =
        ("minutes", 10u32, (23, 0), "sunrise".to_string());
    match &start.action {
        ActionView::Off => act0 = "off",
        ActionView::On { until: None } => act0 = "on",
        ActionView::On {
            until: Some(UntilView::Minutes { minutes }),
        } => minutes0 = *minutes,
        ActionView::On {
            until: Some(UntilView::Time { at }),
        } => (act0, until_at0) = ("until_time", *at),
        ActionView::On {
            until: Some(UntilView::Sun { event, .. }),
        } => (act0, until_event0) = ("until_sun", event.clone()),
    }
    let act = RwSignal::new(act0);
    let minutes = RwSignal::new(minutes0.to_string());
    let until_at = RwSignal::new(hm(until_at0));
    let until_event = RwSignal::new(until_event0);
    let error = RwSignal::new(None::<String>);
    let busy = RwSignal::new(false);

    let is_valve = move || switch_kind(hub, &switch.get()) == "valve";
    let switches = move || {
        hub.devices.with(|ds| {
            ds.iter()
                .filter(|d| d.switch.is_some() && d.state != "hidden")
                .map(|d| (d.id.clone(), d.name.clone()))
                .collect::<Vec<_>>()
        })
    };
    let sensors = move || {
        hub.devices.with(|ds| {
            ds.iter()
                .filter(|d| !d.readings.is_empty() && d.state != "hidden")
                .map(|d| (d.id.clone(), d.name.clone(), d.readings.clone()))
                .collect::<Vec<_>>()
        })
    };

    let build = move || -> Result<RuleView, String> {
        let one = |t: String| parse_times(&t).and_then(|v| v.first().copied());
        let when = match mode.get_untracked() {
            "time" => WhenView::Time {
                times: parse_times(&times.get_untracked()).ok_or(EN.auto_times)?,
                days: days.get_untracked(),
            },
            "sensor" => WhenView::Sensor {
                device: sensor.get_untracked(),
                kind: reading.get_untracked(),
                below: below.get_untracked(),
                level: level
                    .get_untracked()
                    .trim()
                    .parse()
                    .map_err(|_| EN.auto_level)?,
                rest_h: rest
                    .get_untracked()
                    .trim()
                    .parse()
                    .map_err(|_| EN.auto_rest)?,
                hours: if hours_on.get_untracked() {
                    Some((
                        one(hours_from.get_untracked()).ok_or(EN.auto_only_between)?,
                        one(hours_to.get_untracked()).ok_or(EN.auto_only_between)?,
                    ))
                } else {
                    None
                },
            },
            _ => WhenView::Sun {
                event: event.get_untracked(),
                offset_min: offset.get_untracked().trim().parse().unwrap_or(0),
            },
        };
        let mins = || -> Result<u32, String> {
            minutes
                .get_untracked()
                .trim()
                .parse()
                .map_err(|_| EN.auto_on_for.to_string())
        };
        let action = if switch_kind(hub, &switch.get_untracked()) == "valve" {
            ActionView::On {
                until: Some(UntilView::Minutes { minutes: mins()? }),
            }
        } else {
            match act.get_untracked() {
                "off" => ActionView::Off,
                "on" => ActionView::On { until: None },
                "until_time" => ActionView::On {
                    until: Some(UntilView::Time {
                        at: one(until_at.get_untracked()).ok_or(EN.auto_until_time)?,
                    }),
                },
                "until_sun" => ActionView::On {
                    until: Some(UntilView::Sun {
                        event: until_event.get_untracked(),
                        offset_min: 0,
                    }),
                },
                _ => ActionView::On {
                    until: Some(UntilView::Minutes { minutes: mins()? }),
                },
            }
        };
        Ok(RuleView {
            id,
            name: name.get_untracked(),
            switch: switch.get_untracked(),
            when,
            action,
            paused: start.paused,
            paused_reason: start.paused_reason.clone(),
            next: None,
            last: None,
        })
    };
    let save = move || match build() {
        Err(e) => error.set(Some(e)),
        Ok(rule) => {
            busy.set(true);
            leptos::task::spawn_local(async move {
                match hub.save_rule(rule).await {
                    Ok(()) => hub.editing.set(None),
                    Err(e) => error.set(Some(e)),
                }
                busy.set(false);
            });
        }
    };
    let remove = move || {
        leptos::task::spawn_local(async move {
            match hub.remove_rule(id).await {
                Ok(()) => hub.editing.set(None),
                Err(e) => error.set(Some(e)),
            }
        });
    };

    let mode_button = move |m: &'static str, label: &'static str| {
        view! {
            <button type="button" class="chip" class:on=move || mode.get() == m
                aria-pressed=move || (mode.get() == m).to_string()
                on:click=move |_| mode.set(m)>{label}</button>
        }
    };
    let day_buttons = move || {
        (1u8..=7)
            .map(|d| {
                let on = move || days.with(|ds| ds.contains(&d));
                view! {
                    <button type="button" class="chip day" class:on=on aria-pressed=move || on().to_string()
                        on:click=move |_| days.update(|ds| {
                            if let Some(i) = ds.iter().position(|x| *x == d) { ds.remove(i); } else { ds.push(d); ds.sort(); }
                        })>{DAYS[d as usize - 1]}</button>
                }
            })
            .collect_view()
    };
    let when_fields = move || {
        match mode.get() {
        "time" => view! {
            <label><span>{EN.auto_times}</span>
                <input type="text" prop:value=move || times.get() on:input=move |e| times.set(event_target_value(&e)) />
            </label>
            <div class="auto-days" role="group" aria-label=EN.auto_days>
                {day_buttons}
                <span class="muted">{move || days.with(Vec::is_empty).then_some(EN.auto_every_day)}</span>
            </div>
        }
        .into_any(),
        "sensor" => {
            let list = sensors();
            let opts = list
                .iter()
                .map(|(id, n, _)| {
                    let id2 = id.clone();
                    view! { <option value=id.clone() selected=move || sensor.get() == id2>{n.clone()}</option> }
                })
                .collect_view();
            if sensor.get_untracked().is_empty()
                && let Some((id, _, r)) = list.first()
            {
                sensor.set(id.clone());
                if let Some(k) = r.first() {
                    reading.set(k.clone());
                }
            }
            let kinds = move || {
                let r = list
                    .iter()
                    .find(|(id, _, _)| *id == sensor.get())
                    .map(|s| s.2.clone())
                    .unwrap_or_default();
                r.into_iter()
                    .map(|k| {
                        let k2 = k.clone();
                        view! { <option value=k.clone() selected=move || reading.get() == k2>{k.clone()}</option> }
                    })
                    .collect_view()
            };
            view! {
                <label><span>{EN.auto_sensor}</span>
                    <select on:change=move |e| sensor.set(event_target_value(&e))>{opts}</select>
                </label>
                <div class="auto-inline">
                    <select aria-label=EN.auto_reading on:change=move |e| reading.set(event_target_value(&e))>{kinds}</select>
                    <select aria-label=EN.auto_level on:change=move |e| below.set(event_target_value(&e) == "below")>
                        <option value="below" selected=move || below.get()>{EN.auto_below}</option>
                        <option value="above" selected=move || !below.get()>{EN.auto_above}</option>
                    </select>
                    <input type="number" inputmode="decimal" aria-label=EN.auto_level class="short"
                        prop:value=move || level.get() on:input=move |e| level.set(event_target_value(&e)) />
                </div>
                <label><span>{EN.auto_rest}</span>
                    <input type="number" min="1" max="168" class="short" prop:value=move || rest.get()
                        on:input=move |e| rest.set(event_target_value(&e)) />
                </label>
                <label class="check">
                    <input type="checkbox" prop:checked=move || hours_on.get()
                        on:change=move |e| hours_on.set(event_target_checked(&e)) />
                    <span>{EN.auto_only_between}</span>
                </label>
                <Show when=move || hours_on.get()>
                    <div class="auto-inline">
                        <input type="time" prop:value=move || hours_from.get() on:input=move |e| hours_from.set(event_target_value(&e)) />
                        <span>{EN.auto_and}</span>
                        <input type="time" prop:value=move || hours_to.get() on:input=move |e| hours_to.set(event_target_value(&e)) />
                    </div>
                </Show>
            }
            .into_any()
        }
        _ => view! {
            <div class="auto-inline">
                <select aria-label=EN.auto_with_sun on:change=move |e| event.set(event_target_value(&e))>
                    <option value="sunrise" selected=move || event.get() == "sunrise">{EN.auto_sunrise}</option>
                    <option value="sunset" selected=move || event.get() == "sunset">{EN.auto_sunset}</option>
                </select>
            </div>
            <label><span>{EN.auto_offset}</span>
                <input type="number" min="-180" max="180" class="short" prop:value=move || offset.get()
                    on:input=move |e| offset.set(event_target_value(&e)) />
            </label>
            <Show when=move || hub.automations.with(|a| a.as_ref().is_some_and(|a| a.place.location.is_none()))>
                <p class="muted">{EN.auto_needs_place}</p>
            </Show>
        }
        .into_any(),
    }
    };
    let do_fields = move || {
        if is_valve() {
            let opts = RUN_CHOICES
                .iter()
                .map(|m| {
                    let v = m.to_string();
                    let v2 = v.clone();
                    view! { <option value=v selected=move || minutes.get() == v2>{EN.sw_minutes.replace("{}", &m.to_string())}</option> }
                })
                .collect_view();
            return view! {
                <label><span>{EN.auto_water_for}</span>
                    <select on:change=move |e| minutes.set(event_target_value(&e))>{opts}</select>
                </label>
            }
            .into_any();
        }
        let opt = move |v: &'static str, label: &'static str| {
            view! { <option value=v selected=move || act.get() == v>{label}</option> }
        };
        view! {
            <label><span class="sr-only">{EN.auto_do}</span>
                <select on:change=move |e| act.set(match event_target_value(&e).as_str() {
                    "off" => "off", "on" => "on", "until_time" => "until_time", "until_sun" => "until_sun", _ => "minutes",
                })>
                    {opt("minutes", EN.auto_on_for)}
                    {opt("until_time", EN.auto_on_until)}
                    {opt("until_sun", EN.auto_with_sun)}
                    {opt("on", EN.auto_on)}
                    {opt("off", EN.auto_off)}
                </select>
            </label>
            {move || match act.get() {
                "minutes" => view! {
                    <label><span>{EN.auto_minutes}</span>
                        <input type="number" min="1" max="1440" class="short" prop:value=move || minutes.get()
                            on:input=move |e| minutes.set(event_target_value(&e)) />
                    </label>
                }.into_any(),
                "until_time" => view! {
                    <input type="time" aria-label=EN.auto_on_until prop:value=move || until_at.get()
                        on:input=move |e| until_at.set(event_target_value(&e)) />
                }.into_any(),
                "until_sun" => view! {
                    <select aria-label=EN.auto_on_until on:change=move |e| until_event.set(event_target_value(&e))>
                        <option value="sunrise" selected=move || until_event.get() == "sunrise">{EN.auto_sunrise}</option>
                        <option value="sunset" selected=move || until_event.get() == "sunset">{EN.auto_sunset}</option>
                    </select>
                }.into_any(),
                _ => ().into_any(),
            }}
        }
        .into_any()
    };
    let switch_opts = move || {
        switches()
            .into_iter()
            .map(|(sid, n)| {
                let s2 = sid.clone();
                view! { <option value=sid selected=move || switch.get() == s2>{n}</option> }
            })
            .collect_view()
    };
    view! {
        <form class="auto-editor" on:submit=move |e: leptos::ev::SubmitEvent| { e.prevent_default(); save(); }>
            <label><span>{EN.auto_name}</span>
                <input type="text" maxlength="60" required prop:value=move || name.get()
                    on:input=move |e| name.set(event_target_value(&e)) />
            </label>
            <label><span>{EN.auto_switch}</span>
                <select on:change=move |e| switch.set(event_target_value(&e))>{switch_opts}</select>
            </label>
            <fieldset>
                <legend>{EN.auto_when}</legend>
                <div class="auto-modes">
                    {mode_button("time", EN.auto_at_time)}
                    {mode_button("sensor", EN.auto_by_sensor)}
                    {mode_button("sun", EN.auto_with_sun)}
                </div>
                {when_fields}
            </fieldset>
            <fieldset>
                <legend>{EN.auto_do}</legend>
                {do_fields}
            </fieldset>
            {move || error.get().map(|e| view! { <p class="error" role="alert">{e}</p> })}
            <div class="auto-buttons">
                <button class="trace-primary" type="submit" disabled=move || busy.get()>{EN.auto_save}</button>
                <button type="button" class="chip" on:click=move |_| hub.editing.set(None)>{EN.auto_cancel}</button>
                {(id != 0).then(|| view! {
                    <button type="button" class="chip danger" on:click=move |_| remove()>{EN.auto_delete}</button>
                })}
            </div>
        </form>
    }
}

/// A placed switch's own automations, with a way to change them.
#[component]
pub fn SwitchAutomations(device: String) -> impl IntoView {
    let hub = expect_context::<Hub>();
    let state = expect_context::<RwSignal<EditorState>>();
    let units = Memo::new(move |_| state.with(|s| s.doc().units));
    let rules = Memo::new(move |_| {
        hub.automations.with(|a| {
            a.as_ref()
                .map(|a| {
                    a.rules
                        .iter()
                        .filter(|r| r.switch == device)
                        .cloned()
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default()
        })
    });
    view! {
        <Show when=move || !rules.with(Vec::is_empty)>
            <div class="switch-autos">
                <h4>{EN.auto_drives}</h4>
                <ul>
                    {move || rules.get().into_iter().map(|r| {
                        let text = format!("{} · {}", r.name, describe_when(&r.when, units.get()));
                        let edit = r.clone();
                        view! {
                            <li class:paused=r.paused>
                                <button class="text-link" on:click=move |_| {
                                    hub.editing.set(Some(edit.clone()));
                                    hub.open.set(true);
                                }>{text}</button>
                            </li>
                        }
                    }).collect_view()}
                </ul>
            </div>
        </Show>
    }
}
