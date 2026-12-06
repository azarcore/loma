//! Messages from Node-RED. The contract:
//! - `loma/announce/<device>`: `{"name","model","brand","readings":[…]}` (retained)
//! - `loma/reading/<device>/<kind>`: `{"value": 32.5, "at": <unix ms, optional>}`

use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;

use crate::store::{Announce, ReadingKind, Store};

/// Something Loma's live stream passes on.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum LiveEvent {
    Reading {
        device: String,
        kind: ReadingKind,
        value: f64,
        at: i64,
    },
    /// A paired key was removed: streams check whether theirs still works.
    KeysChanged,
    /// A switch's state or timed run changed.
    Switch {
        device: String,
        state: crate::store::SwitchState,
        run_ends: Option<i64>,
    },
    /// A command got no answer from its device.
    NoAnswer { device: String },
    /// An automation fired, was skipped or paused itself.
    Rule {
        rule: i64,
        outcome: String,
        reason: Option<String>,
    },
    /// Automations or the Hub's place changed (or its clock is held): refresh.
    RulesChanged,
}

/// Fans live events out to every open stream.
#[derive(Clone)]
pub struct Live(broadcast::Sender<LiveEvent>);

impl Default for Live {
    fn default() -> Self {
        Live(broadcast::channel(256).0)
    }
}

impl Live {
    pub fn send(&self, e: LiveEvent) {
        let _ = self.0.send(e); // nobody listening is fine
    }

    pub fn subscribe(&self) -> broadcast::Receiver<LiveEvent> {
        self.0.subscribe()
    }
}

/// One queue for every command, drained by a single publisher, so commands
/// reach the devices in the order the Switcher made them.
pub type CommandSink = std::sync::Arc<dyn Fn(crate::switcher::Command) + Send + Sync>;

pub fn command_queue() -> (
    CommandSink,
    tokio::sync::mpsc::UnboundedReceiver<crate::switcher::Command>,
) {
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    (
        std::sync::Arc::new(move |c| {
            let _ = tx.send(c);
        }),
        rx,
    )
}

/// Send the Switcher's commands and tell Loma about its events. Call it
/// while still holding the Switcher's lock, so two requests can't swap order.
pub fn apply(
    s: &crate::api::AppState,
    (commands, events): (
        Vec<crate::switcher::Command>,
        Vec<crate::switcher::SwitchEventOut>,
    ),
) {
    for c in commands {
        (s.command)(c);
    }
    for e in events {
        s.live.send(match e {
            crate::switcher::SwitchEventOut::State {
                device,
                state,
                run_ends,
            } => LiveEvent::Switch {
                device,
                state,
                run_ends,
            },
            crate::switcher::SwitchEventOut::NoAnswer { device } => LiveEvent::NoAnswer { device },
        });
    }
}

/// Tell Loma what the Automator did.
pub fn apply_rules(s: &crate::api::AppState, outs: Vec<crate::automator::RuleOut>) {
    use crate::automator::RuleOut;
    for o in outs {
        s.live.send(match o {
            RuleOut::Fired { rule } => LiveEvent::Rule {
                rule,
                outcome: "fired".into(),
                reason: None,
            },
            RuleOut::Skipped { rule, reason } => LiveEvent::Rule {
                rule,
                outcome: "skipped".into(),
                reason: Some(reason),
            },
            RuleOut::Paused { rule, reason } => LiveEvent::Rule {
                rule,
                outcome: "paused".into(),
                reason: Some(reason),
            },
            RuleOut::Waiting => LiveEvent::RulesChanged,
        });
    }
}

/// Once a second: timed runs, unanswered commands and retries (Switcher),
/// then automations. Both locks are held while commands are queued
/// (Switcher first, then Automator, everywhere).
pub fn tick(s: &crate::api::AppState, now: i64) {
    let mut sw = s.switcher.lock().unwrap_or_else(|e| e.into_inner());
    let mut auto = s.automator.lock().unwrap_or_else(|e| e.into_inner());
    let (mut commands, mut events) = sw.tick(now);
    let (rule_commands, mut outs) = auto.tick(&mut sw, now);
    for e in &events {
        if let crate::switcher::SwitchEventOut::NoAnswer { device } = e {
            outs.extend(auto.no_answer(device, now));
        }
    }
    // everyone sees a rule's run start at once; the state follows
    for c in &rule_commands {
        if let Some(i) = s.store.switch_info(&c.device).ok().flatten() {
            events.push(crate::switcher::SwitchEventOut::State {
                device: c.device.clone(),
                state: i.state,
                run_ends: i.run_ends,
            });
        }
    }
    commands.extend(rule_commands);
    apply(s, (commands, events));
    apply_rules(s, outs);
}

#[derive(Deserialize)]
struct StateMsg {
    on: bool,
}

/// Any MQTT message: switch states go to the Switcher, the rest to
/// `handle_message`.
pub fn on_message(s: &crate::api::AppState, topic: &str, payload: &[u8], now: i64) {
    if let Some(device) = topic.strip_prefix("loma/state/") {
        if !valid_device(device) {
            return;
        }
        match serde_json::from_slice::<StateMsg>(payload) {
            Ok(m) => {
                let mut sw = s.switcher.lock().unwrap_or_else(|e| e.into_inner());
                let out = sw.device_state(device, m.on, now);
                apply(s, out);
            }
            Err(e) => eprintln!("mqtt {topic}: bad state: {e}"),
        }
        return;
    }
    handle_message(&s.store, &s.live, topic, payload, now);
}

/// A device id we accept: short, lower-case letters, digits and `-_.:`.
pub fn valid_device(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && !id.contains("..")
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "-_.:".contains(c))
}

#[derive(Deserialize)]
struct ReadingMsg {
    value: f64,
    at: Option<i64>,
}

/// Handle one MQTT message; anything that doesn't fit the contract is
/// logged and ignored.
pub fn handle_message(store: &Store, live: &Live, topic: &str, payload: &[u8], now: i64) {
    let parts: Vec<&str> = topic.split('/').collect();
    let result = match parts.as_slice() {
        // an empty retained announce only clears Node-RED's copy
        ["loma", "announce", _] if payload.is_empty() => Ok(()),
        ["loma", "announce", device] if valid_device(device) => {
            match serde_json::from_slice::<Announce>(payload) {
                Ok(a) => store.announce(device, a, now).map_err(|e| e.to_string()),
                Err(e) => Err(format!("bad announce: {e}")),
            }
        }
        ["loma", "reading", device, kind] if valid_device(device) => {
            match (
                ReadingKind::parse(kind),
                serde_json::from_slice::<ReadingMsg>(payload),
            ) {
                (Some(kind), Ok(m)) if m.value.is_finite() => {
                    let at = m.at.unwrap_or(now);
                    store
                        .record(device, kind, m.value, at)
                        .map(|_| {
                            live.send(LiveEvent::Reading {
                                device: device.to_string(),
                                kind,
                                value: m.value,
                                at,
                            })
                        })
                        .map_err(|e| e.to_string())
                }
                (None, _) => Err(format!("unknown reading {kind}")),
                _ => Err("bad reading".into()),
            }
        }
        _ => Err("not for the Hub".into()),
    };
    if let Err(e) = result {
        eprintln!("mqtt {topic}: {e}");
    }
}
