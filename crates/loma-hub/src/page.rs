//! The Hub page: what people see at `http://<computer>:7811` on the home
//! network. Plain HTML in Loma's look; its buttons are form posts.

use std::collections::HashMap;

use axum::extract::{Form, Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{Html, IntoResponse, Redirect, Response};

use crate::api::{AppState, LOMA_URL};
use crate::mqtt::LiveEvent;

pub fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// The link the QR code holds: opens Loma and pairs with this Hub.
pub fn pairing_link(address: &str, code: &str) -> String {
    format!("{LOMA_URL}#hub={}&code={code}", encode(address))
}

fn qr_svg(text: &str) -> String {
    qrcode::QrCode::new(text.as_bytes())
        .map(|q| {
            q.render::<qrcode::render::svg::Color>()
                .min_dimensions(200, 200)
                .quiet_zone(true)
                .build()
        })
        .unwrap_or_default()
}

/// Forms are only accepted from the Hub page itself, not from other sites.
fn same_site(headers: &HeaderMap) -> bool {
    let Some(origin) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) else {
        return true; // not a browser cross-site post
    };
    let host = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    !host.is_empty() && (origin == format!("http://{host}") || origin == format!("https://{host}"))
}

fn fmt_time(ms: i64) -> String {
    // days ago is enough on this page
    let days = (crate::api::now_ms() - ms) / 86_400_000;
    match days {
        0 => "today".into(),
        1 => "yesterday".into(),
        d => format!("{d} days ago"),
    }
}

/// What anyone gets who may not open the Hub page: where it does open.
pub fn home_only(s: &AppState) -> Response {
    let home = format!("http://{}:{}", s.info.lan_host, s.info.port);
    // no address to give when the Hub couldn't find its own
    let at = if s.info.lan_host == "localhost" {
        "this computer's address on your home network".to_string()
    } else {
        format!("<a href=\"{0}\">{0}</a>", escape(&home))
    };
    let html = format!(
        "<!doctype html><html lang=\"en\"><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
         <title>Loma Hub</title>\
         <body style=\"font-family:system-ui,sans-serif;line-height:1.55;max-width:520px;margin:40px auto;padding:0 16px\">\
         <h1>Open this page at home</h1>\
         <p>The Hub page only opens on your home network, because it shows your pairing code \
         and device password. There, open {at}.</p>\
         <p>On the Hub computer itself, use that address too, not <code>localhost</code>.</p>"
    );
    (StatusCode::FORBIDDEN, Html(html)).into_response()
}

pub async fn page(State(s): State<AppState>) -> Response {
    let now = s.now();
    let code = match s.store.open_code(now) {
        Ok(Some(c)) => c,
        _ => s.store.new_code(now).unwrap_or_default(),
    };
    let address = s.address();
    let link = pairing_link(&address, &code);
    let qr = qr_svg(&link);
    let demo_on = s.store.setting("demo").ok().flatten().as_deref() == Some("on");
    let password = s
        .store
        .setting("mqtt-password")
        .ok()
        .flatten()
        .unwrap_or_default();
    let keys = s.store.keys().unwrap_or_default();
    let key_rows: String = if keys.is_empty() {
        "<p class=\"muted\">Nothing paired yet.</p>".into()
    } else {
        keys.iter()
            .map(|(id, label, created)| {
                format!(
                    "<li><span>{} <small>paired {}</small></span>\
                     <form method=\"post\" action=\"/keys/{id}/remove\"><button>Remove</button></form></li>",
                    escape(label),
                    fmt_time(*created)
                )
            })
            .collect::<Vec<_>>()
            .join("")
    };
    let remote = (s.remote_block)(&s);
    let keys_list = format!("<ul class=\"keys\">{key_rows}</ul>");
    let html = format!(
        include_str!("page.html"),
        version = escape(&s.info.version),
        code = escape(&code),
        qr = qr,
        link = escape(&link),
        address = escape(&address),
        remote = remote,
        demo_state = if demo_on { "on" } else { "off" },
        demo_button = if demo_on {
            "Turn demo sensors off"
        } else {
            "Turn demo sensors on"
        },
        demo_value = if demo_on { "0" } else { "1" },
        host = escape(&s.info.lan_host),
        password = escape(&password),
        keys = keys_list,
    );
    Html(html).into_response()
}

pub async fn new_code(State(s): State<AppState>, headers: HeaderMap) -> Response {
    if !same_site(&headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let _ = s.store.new_code(s.now());
    Redirect::to("/#pair").into_response()
}

pub async fn demo(
    State(s): State<AppState>,
    headers: HeaderMap,
    Form(f): Form<HashMap<String, String>>,
) -> Response {
    if !same_site(&headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let on = f.get("on").map(String::as_str) == Some("1");
    let _ = s.store.set_setting("demo", if on { "on" } else { "off" });
    if on {
        demo_rules(&s);
    }
    (s.demo)(on);
    Redirect::to("/#demo").into_response()
}

/// The first time the demo is turned on: two example automations, paused,
/// so people can see what rules look like and try them.
fn demo_rules(s: &AppState) {
    use crate::rules::{Action, Rule, SunEvent, Until, When};
    if s.store.setting("demo_rules").ok().flatten().is_some() {
        return;
    }
    let rules = [
        Rule {
            id: 0,
            name: "Demo morning watering".into(),
            switch: "demo-valve".into(),
            when: When::Time {
                times: vec![(6, 0)],
                days: vec![],
            },
            action: Action::On {
                until: Some(Until::Minutes { minutes: 10 }),
            },
            paused: true,
            paused_reason: None,
        },
        Rule {
            id: 0,
            name: "Demo porch light".into(),
            switch: "demo-light".into(),
            when: When::Sun {
                event: SunEvent::Sunset,
                offset_min: 0,
            },
            action: Action::On {
                until: Some(Until::Time { at: (23, 0) }),
            },
            paused: true,
            paused_reason: None,
        },
    ];
    for r in &rules {
        if let Ok(id) = s.store.add_rule(r) {
            s.automator
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .changed(id, s.now());
        }
    }
    let _ = s.store.set_setting("demo_rules", "added");
}

pub async fn remote_on(State(s): State<AppState>, headers: HeaderMap) -> Response {
    if !same_site(&headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if let Some(ts) = s.tailscale.clone() {
        // `tailscale up` waits a few seconds: keep it off the async threads
        let _ = tokio::task::spawn_blocking(move || ts.up()).await;
    }
    Redirect::to("/#remote").into_response()
}

pub async fn remove_key(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    if !same_site(&headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let _ = s.store.remove_key(id);
    s.live.send(LiveEvent::KeysChanged);
    Redirect::to("/#paired").into_response()
}
