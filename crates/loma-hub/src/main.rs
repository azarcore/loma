//! The Loma Hub program: opens the store, listens to Node-RED over MQTT, and
//! serves Loma's API and the Hub page.
//!
//! Settings (environment): `LOMA_DATA` (default `/data`), `LOMA_PORT` (7811),
//! `LOMA_MQTT` (`127.0.0.1:1883`), `LOMA_MQTT_USER` (`loma-internal`) and
//! `LOMA_MQTT_PASSWORD_FILE` (`$LOMA_DATA/mqtt-internal-password`) for the
//! Hub's own MQTT login, `LOMA_DEVICE_PASSWORD_FILE` (`$LOMA_DATA/mqtt-password`)
//! for the device login shown to people, `LOMA_HOST` (this computer's address
//! on the home network; found automatically when unset).

use std::net::{SocketAddr, UdpSocket};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use loma_hub::api::{AppState, HubInfo, now_ms, serve};
use loma_hub::mqtt::Live;
use loma_hub::pairing::Throttle;
use loma_hub::store::Store;
use rumqttc::{AsyncClient, Event, MqttOptions, Packet, QoS};

fn env(key: &str, default: &str) -> String {
    std::env::var(key).unwrap_or_else(|_| default.to_string())
}

/// This computer's address on the home network (no packets are sent).
fn lan_address() -> String {
    UdpSocket::bind("0.0.0.0:0")
        .and_then(|s| {
            s.connect("192.0.2.1:9")?;
            s.local_addr()
        })
        .map(|a| a.ip().to_string())
        .unwrap_or_else(|_| "localhost".into())
}

#[tokio::main]
async fn main() {
    let data = PathBuf::from(env("LOMA_DATA", "/data"));
    let port: u16 = env("LOMA_PORT", "7811").parse().unwrap_or(7811);
    let mqtt = env("LOMA_MQTT", "127.0.0.1:1883");
    let read = |var: &str, default: &str| {
        let path = std::env::var(var)
            .map(PathBuf::from)
            .unwrap_or_else(|_| data.join(default));
        std::fs::read_to_string(path)
            .map(|p| p.trim().to_string())
            .unwrap_or_default()
    };
    let mqtt_user = env("LOMA_MQTT_USER", "loma-internal");
    let password = read("LOMA_MQTT_PASSWORD_FILE", "mqtt-internal-password");
    let device_password = read("LOMA_DEVICE_PASSWORD_FILE", "mqtt-password");
    let host = std::env::var("LOMA_HOST").unwrap_or_else(|_| lan_address());

    std::fs::create_dir_all(&data).expect("the data folder can be made");
    let store = Arc::new(Store::open(&data.join("hub.sqlite")).expect("the store opens"));
    if !device_password.is_empty() {
        let _ = store.set_setting("mqtt-password", &device_password);
    }

    // MQTT: everything from Node-RED, and the demo switch back to it
    let (mqtt_host, mqtt_port) = mqtt
        .rsplit_once(':')
        .map(|(h, p)| (h.to_string(), p.parse().unwrap_or(1883)))
        .unwrap_or((mqtt.clone(), 1883));
    let mut opts = MqttOptions::new("loma-hub", mqtt_host, mqtt_port);
    opts.set_keep_alive(Duration::from_secs(30));
    if !password.is_empty() {
        opts.set_credentials(mqtt_user, password);
    }
    let (client, mut events) = AsyncClient::new(opts, 64);
    let live = Live::default();

    // a year of history is kept: tidy once a day
    {
        let store = store.clone();
        tokio::spawn(async move {
            let mut every = tokio::time::interval(Duration::from_secs(86_400));
            loop {
                every.tick().await;
                if let Ok(n) = store.prune(now_ms())
                    && n > 0
                {
                    eprintln!("history: removed {n} readings older than a year");
                }
            }
        });
    }

    let demo_client = client.clone();
    let state = AppState {
        store: store.clone(),
        live,
        throttle: Arc::new(Mutex::new(Throttle::default())),
        info: Arc::new(HubInfo {
            version: env!("CARGO_PKG_VERSION").into(),
            lan_host: host,
            port,
        }),
        remote: Arc::new(RwLock::new(None)),
        demo: Arc::new(move |on| {
            let c = demo_client.clone();
            tokio::spawn(async move {
                let _ = c
                    .publish(
                        "loma/hub/demo",
                        QoS::AtLeastOnce,
                        true,
                        if on { "on" } else { "off" },
                    )
                    .await;
            });
        }),
        clock: Arc::new(now_ms),
        remote_block: Arc::new(|_| String::new()),
        tailscale: None,
        served: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        switcher: Arc::new(Mutex::new(loma_hub::switcher::Switcher::new(store.clone()))),
        automator: Arc::new(Mutex::new(loma_hub::automator::Automator::new(
            store.clone(),
        ))),
        command: {
            // one publisher, so commands leave in the order they were made
            let (sink, mut queue) = loma_hub::mqtt::command_queue();
            let c = client.clone();
            tokio::spawn(async move {
                while let Some(cmd) = queue.recv().await {
                    let mut body = serde_json::json!({ "on": cmd.on });
                    if let Some(s) = cmd.auto_off_s {
                        body["auto_off_s"] = s.into();
                    }
                    let topic = format!("loma/command/{}", cmd.device);
                    let _ = c
                        .publish(topic, QoS::AtLeastOnce, false, body.to_string())
                        .await;
                }
            });
            sink
        },
        sent: Arc::new(Mutex::new(Vec::new())),
    };
    // remote access, when the tailscale program is here (it is in the container)
    // only a missing program counts as none: any other trouble must not open
    // the Hub page to this computer's loopback address
    let has_tailscale = !std::process::Command::new("tailscale")
        .arg("version")
        .output()
        .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound);
    let state = if has_tailscale {
        let ts: Arc<dyn loma_hub::tailscale::Tailscale> = Arc::new(loma_hub::tailscale::Cli {
            socket: data.join("tailscale/sock").to_string_lossy().into_owned(),
            port,
        });
        let state = loma_hub::tailscale::with_tailscale(state, ts.clone());
        let bg = state.clone();
        tokio::spawn(async move {
            let mut every = tokio::time::interval(Duration::from_secs(15));
            loop {
                every.tick().await;
                let (ts, s) = (ts.clone(), bg.clone());
                let _ = tokio::task::spawn_blocking(move || loma_hub::tailscale::refresh(&*ts, &s))
                    .await;
            }
        });
        state
    } else {
        state
    };
    // MQTT: everything from Node-RED, the demo switch and commands back to it
    {
        let (state, client) = (state.clone(), client.clone());
        tokio::spawn(async move {
            let mut restarted = false;
            loop {
                match events.poll().await {
                    Ok(Event::Incoming(Packet::ConnAck(_))) => {
                        for t in ["loma/announce/+", "loma/reading/+/+", "loma/state/+"] {
                            let _ = client.subscribe(t, QoS::AtLeastOnce).await;
                        }
                        // keep Node-RED's demo switch as the person left it
                        let on =
                            state.store.setting("demo").ok().flatten().as_deref() == Some("on");
                        let _ = client
                            .publish(
                                "loma/hub/demo",
                                QoS::AtLeastOnce,
                                true,
                                if on { "on" } else { "off" },
                            )
                            .await;
                        // once per start: carry on running valves, close forgotten ones
                        if !restarted {
                            restarted = true;
                            let mut sw = state.switcher.lock().unwrap_or_else(|e| e.into_inner());
                            let out = sw.restart(now_ms());
                            loma_hub::mqtt::apply(&state, out);
                        }
                    }
                    Ok(Event::Incoming(Packet::Publish(p))) => {
                        loma_hub::mqtt::on_message(&state, &p.topic, &p.payload, now_ms());
                    }
                    Ok(_) => {}
                    Err(e) => {
                        eprintln!("mqtt: {e}; trying again in 5 s");
                        tokio::time::sleep(Duration::from_secs(5)).await;
                    }
                }
            }
        });
    }

    // timed runs, unanswered commands, retries and automations, once a second
    {
        let state = state.clone();
        tokio::spawn(async move {
            let mut every = tokio::time::interval(Duration::from_secs(1));
            loop {
                every.tick().await;
                loma_hub::mqtt::tick(&state, now_ms());
            }
        });
    }

    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("the Hub port is free");
    eprintln!("Loma Hub on http://{}:{port}", state.info.lan_host);
    serve(listener, state).await.expect("the Hub serves");
}
