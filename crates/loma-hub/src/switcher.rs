//! Switching devices: requests from Loma become commands; device reports
//! confirm them. The Hub owns timed runs (valves always have one), notices
//! commands that get no answer, retries an "off" until the device obeys,
//! and closes valves left open across a restart. No clock or MQTT in here:
//! callers pass the time and send the commands, so it's tested with a fake
//! clock.

use std::collections::HashMap;
use std::sync::Arc;

use crate::store::{Store, SwitchEvent, SwitchKind, SwitchState, Who};

/// How long a command may go unanswered before Loma is told (ms).
pub const ANSWER_MS: i64 = 10_000;
/// Retries of an unanswered off: every 30 s for 10 minutes, then every 5.
const RETRY_FAST_MS: i64 = 30_000;
const RETRY_FAST_FOR_MS: i64 = 10 * 60_000;
const RETRY_SLOW_MS: i64 = 5 * 60_000;
/// The device's own off-timer runs this much past the Hub's (seconds).
const DEVICE_TIMER_SLACK_S: u32 = 30;
const MAX_MINUTES: u32 = 120;
/// A rule may keep a plug or light on this long (ms).
const MAX_OTHER_MS: i64 = 24 * 3_600_000;

/// Something to send to a device (through Node-RED).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    pub device: String,
    pub on: bool,
    /// The device's own safety timer, where it has one (seconds).
    pub auto_off_s: Option<u32>,
}

/// Something Loma should hear about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SwitchEventOut {
    State {
        device: String,
        state: SwitchState,
        run_ends: Option<i64>,
    },
    NoAnswer {
        device: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwitchError {
    NotASwitch,
    BadMinutes,
}

#[derive(Clone, Debug)]
struct Pending {
    on: bool,
    sent: i64,
    who: Who,
    told: bool,
}

#[derive(Clone, Copy, Debug)]
struct OffRetry {
    started: i64,
    next: i64,
    failed: bool,
}

pub struct Switcher {
    store: Arc<Store>,
    pending: HashMap<String, Pending>,
    retries: HashMap<String, OffRetry>,
}

impl Switcher {
    pub fn new(store: Arc<Store>) -> Switcher {
        Switcher {
            store,
            pending: HashMap::new(),
            retries: HashMap::new(),
        }
    }

    fn state_event(&self, device: &str) -> Option<SwitchEventOut> {
        let i = self.store.switch_info(device).ok().flatten()?;
        Some(SwitchEventOut::State {
            device: device.to_string(),
            state: i.state,
            run_ends: i.run_ends,
        })
    }

    fn turn_off(&mut self, device: &str, who: Who, now: i64) -> Command {
        let _ = self.store.set_run(device, None);
        self.pending.insert(
            device.to_string(),
            Pending {
                on: false,
                sent: now,
                who,
                told: false,
            },
        );
        self.retries.insert(
            device.to_string(),
            OffRetry {
                started: now,
                next: now + RETRY_FAST_MS,
                failed: false,
            },
        );
        Command {
            device: device.to_string(),
            on: false,
            auto_off_s: None,
        }
    }

    /// A person asks for on or off. Valves always run for `minutes` (their
    /// default when None); others only when given.
    pub fn request(
        &mut self,
        device: &str,
        on: bool,
        minutes: Option<u32>,
        who: Who,
        now: i64,
    ) -> Result<Vec<Command>, SwitchError> {
        if let Some(m) = minutes
            && !(1..=MAX_MINUTES).contains(&m)
        {
            return Err(SwitchError::BadMinutes);
        }
        self.request_until(
            device,
            on,
            minutes.map(|m| now + i64::from(m) * 60_000),
            who,
            now,
        )
    }

    /// On (until `ends`, if given) or off, from a person or a rule. A valve
    /// always gets an end: its default run when None, at most 120 minutes;
    /// others at most a day.
    pub fn request_until(
        &mut self,
        device: &str,
        on: bool,
        ends: Option<i64>,
        who: Who,
        now: i64,
    ) -> Result<Vec<Command>, SwitchError> {
        let info = self
            .store
            .switch_info(device)
            .ok()
            .flatten()
            .ok_or(SwitchError::NotASwitch)?;
        if !on {
            return Ok(vec![self.turn_off(device, who, now)]);
        }
        let valve = info.kind == SwitchKind::Valve;
        let ends = match ends {
            None if valve => Some(now + i64::from(info.minutes.clamp(1, MAX_MINUTES)) * 60_000),
            e => e,
        };
        let max = if valve {
            i64::from(MAX_MINUTES) * 60_000
        } else {
            MAX_OTHER_MS
        };
        if let Some(e) = ends
            && !(1..=max).contains(&(e - now))
        {
            return Err(SwitchError::BadMinutes);
        }
        let _ = self.store.set_run(device, ends);
        self.retries.remove(device);
        self.pending.insert(
            device.to_string(),
            Pending {
                on: true,
                sent: now,
                who,
                told: false,
            },
        );
        // the device's own timer, a little after the Hub's, for runs up to two
        // hours (a rule's all-evening light relies on the Hub: device timers
        // don't all reach that far)
        let auto_off_s = ends
            .filter(|e| e - now <= i64::from(MAX_MINUTES) * 60_000)
            .map(|e| ((e - now + 999) / 1000) as u32 + DEVICE_TIMER_SLACK_S);
        Ok(vec![Command {
            device: device.to_string(),
            on: true,
            auto_off_s,
        }])
    }

    /// On, an "on" asked for and not yet answered, or an off that keeps
    /// failing (it may well be on).
    pub fn is_on(&self, device: &str) -> bool {
        let state = self
            .store
            .switch_info(device)
            .ok()
            .flatten()
            .map(|i| i.state);
        if state == Some(SwitchState::Failed) {
            return true;
        }
        match self.pending.get(device) {
            Some(p) => p.on,
            None => state == Some(SwitchState::On),
        }
    }

    /// The device reports it is on or off.
    pub fn device_state(
        &mut self,
        device: &str,
        on: bool,
        now: i64,
    ) -> (Vec<Command>, Vec<SwitchEventOut>) {
        let Some(info) = self.store.switch_info(device).ok().flatten() else {
            return (Vec::new(), Vec::new());
        };
        let mut commands = Vec::new();
        let new_state = if on {
            SwitchState::On
        } else {
            SwitchState::Off
        };
        // an "on" asked for and not yet confirmed keeps its run through any
        // older or stray "off" the device reports meanwhile
        let on_asked = self.pending.get(device).is_some_and(|p| p.on);
        let who = match self.pending.get(device).cloned() {
            // the answer we were waiting for
            Some(p) if p.on == on => {
                self.pending.remove(device);
                Some(p.who)
            }
            // a late answer to an earlier request: show it, but don't act on it
            Some(_) => None,
            // nobody asked: it was switched at the device
            None => {
                if on && info.kind == SwitchKind::Valve && info.run_ends.is_none() {
                    let m = info.minutes.clamp(1, MAX_MINUTES);
                    let _ = self
                        .store
                        .set_run(device, Some(now + i64::from(m) * 60_000));
                    commands.push(Command {
                        device: device.to_string(),
                        on: true,
                        auto_off_s: Some(m * 60 + DEVICE_TIMER_SLACK_S),
                    });
                }
                Some(Who::Device)
            }
        };
        if !on && !on_asked {
            self.retries.remove(device);
            let _ = self.store.set_run(device, None);
        }
        let changed = !matches!(
            (info.state, new_state),
            (SwitchState::On, SwitchState::On) | (SwitchState::Off, SwitchState::Off)
        );
        let _ = self.store.switch_state(device, new_state, now);
        if changed && let Some(who) = who {
            let _ = self
                .store
                .log_switch(device, SwitchEvent { at: now, on, who });
        }
        (commands, self.state_event(device).into_iter().collect())
    }

    /// Time passes: runs end, silence is reported, offs are retried.
    pub fn tick(&mut self, now: i64) -> (Vec<Command>, Vec<SwitchEventOut>) {
        let mut commands = Vec::new();
        let mut events = Vec::new();
        for (device, ends) in self.store.runs().unwrap_or_default() {
            if ends <= now {
                commands.push(self.turn_off(&device, Who::Timer, now));
                events.extend(self.state_event(&device));
            }
        }
        // a valve never stays open without a run, whatever got it there
        // (a kind changed while on, a race between requests)
        for d in self.store.devices().unwrap_or_default() {
            let Some(sw) = d.switch else { continue };
            if sw.kind == SwitchKind::Valve
                && sw.state == SwitchState::On
                && sw.run_ends.is_none()
                && !self.pending.contains_key(&d.id)
                && !self.retries.contains_key(&d.id)
            {
                let m = sw.minutes.clamp(1, MAX_MINUTES);
                let _ = self.store.set_run(&d.id, Some(now + i64::from(m) * 60_000));
                commands.push(Command {
                    device: d.id.clone(),
                    on: true,
                    auto_off_s: Some(m * 60 + DEVICE_TIMER_SLACK_S),
                });
                events.extend(self.state_event(&d.id));
            }
        }
        for (device, p) in self.pending.iter_mut() {
            if !p.told && now - p.sent >= ANSWER_MS {
                p.told = true;
                events.push(SwitchEventOut::NoAnswer {
                    device: device.clone(),
                });
            }
        }
        let due: Vec<String> = self
            .retries
            .iter()
            .filter(|(_, r)| now >= r.next)
            .map(|(d, _)| d.clone())
            .collect();
        for device in due {
            let Some(r) = self.retries.get_mut(&device) else {
                continue;
            };
            if !r.failed && now - r.started >= RETRY_FAST_FOR_MS {
                r.failed = true;
                let _ = self.store.switch_state(&device, SwitchState::Failed, now);
                events.extend(self.state_event(&device));
            }
            let Some(r) = self.retries.get_mut(&device) else {
                continue;
            };
            r.next = now
                + if r.failed {
                    RETRY_SLOW_MS
                } else {
                    RETRY_FAST_MS
                };
            commands.push(Command {
                device: device.clone(),
                on: false,
                auto_off_s: None,
            });
        }
        (commands, events)
    }

    /// After the Hub starts: runs still going carry on; a valve on with no
    /// run (or a run already over) is closed.
    pub fn restart(&mut self, now: i64) -> (Vec<Command>, Vec<SwitchEventOut>) {
        let mut commands = Vec::new();
        let mut events = Vec::new();
        for d in self.store.devices().unwrap_or_default() {
            let Some(sw) = d.switch else { continue };
            let open = matches!(sw.state, SwitchState::On | SwitchState::Failed);
            let over = sw.run_ends.is_some_and(|e| e <= now);
            if over || (open && sw.kind == SwitchKind::Valve && sw.run_ends.is_none()) {
                commands.push(self.turn_off(&d.id, Who::Restart, now));
                events.extend(self.state_event(&d.id));
            }
        }
        (commands, events)
    }
}
