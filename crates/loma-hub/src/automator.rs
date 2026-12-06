//! Runs automations: each tick, decides which rules fire now and switches
//! through the Switcher (so valve runs, device timers and retries all apply).
//! No clock in here: callers pass the time.
//!
//! - Time and sun rules fire at their moment; a moment missed by more than
//!   two minutes (the Hub was off) is skipped, never run late.
//! - Sensor rules fire while the reading is past the level, rested and
//!   within their hours; three firings without the reading recovering pause
//!   the rule with the reason.
//! - "Already on" is skipped; a person's run is never changed.
//! - A clock that reads earlier than the last time the Hub saw (a Pi booting
//!   without the network) holds every rule until it catches up.

use std::sync::Arc;

use crate::rules::{Action, Outcome, Place, Rule, RuleEvent, When};
use crate::schedule::{end_of, local_minutes, next_due};
use crate::store::{Store, SwitchKind, Who};
use crate::switcher::{Command, Switcher};

/// A time or sun moment this late still runs (ms).
pub const GRACE_MS: i64 = 2 * 60_000;
/// A reading older than this counts as none (ms).
pub const STALE_MS: i64 = 2 * 3_600_000;
/// Firings in a row without the reading recovering before a rule pauses.
pub const STRIKES: u8 = 3;
const HOUR: i64 = 3_600_000;
/// A "no answer" this soon after a rule switched is the rule's (ms).
const NO_ANSWER_WINDOW_MS: i64 = 15_000;
/// How often the Hub notes the time it saw (ms).
const SEEN_EVERY_MS: i64 = 60_000;

/// What Loma hears about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RuleOut {
    Fired {
        rule: i64,
    },
    Skipped {
        rule: i64,
        reason: String,
    },
    Paused {
        rule: i64,
        reason: String,
    },
    /// The Hub's clock is behind the last time it saw: rules wait.
    Waiting,
}

pub struct Automator {
    store: Arc<Store>,
    waiting: bool,
}

impl Automator {
    pub fn new(store: Arc<Store>) -> Automator {
        Automator {
            store,
            waiting: false,
        }
    }

    /// Whether rules are holding for the clock.
    pub fn waiting(&self) -> bool {
        self.waiting
    }

    /// A rule was made or changed: its time moments count from now, so a
    /// 6:00 rule made at 6:01 waits for tomorrow.
    pub fn changed(&self, rule: i64, now: i64) {
        let mut st = self.store.rule_state(rule).unwrap_or_default();
        st.last_due = Some(now);
        let _ = self.store.set_rule_state(rule, &st);
    }

    pub fn tick(&mut self, sw: &mut Switcher, now: i64) -> (Vec<Command>, Vec<RuleOut>) {
        let mut commands = Vec::new();
        let mut out = Vec::new();
        let seen = self.store.last_seen().ok().flatten();
        if seen.is_some_and(|s| now < s) {
            if !self.waiting {
                self.waiting = true;
                out.push(RuleOut::Waiting);
            }
            return (commands, out);
        }
        self.waiting = false;
        if seen.is_none_or(|s| now - s >= SEEN_EVERY_MS) {
            let _ = self.store.set_last_seen(now);
        }
        let paused_all = self.store.paused_all().unwrap_or(false);
        let place = self.store.place().unwrap_or_default();
        for rule in self.store.rules().unwrap_or_default() {
            let paused = paused_all || rule.paused;
            match &rule.when {
                When::Time { .. } | When::Sun { .. } => {
                    self.moment(&rule, &place, paused, sw, now, &mut commands, &mut out)
                }
                When::Sensor { .. } => {
                    self.sensor(&rule, &place, paused, sw, now, &mut commands, &mut out)
                }
            }
        }
        (commands, out)
    }

    #[allow(clippy::too_many_arguments)]
    fn moment(
        &self,
        rule: &Rule,
        place: &Place,
        paused: bool,
        sw: &mut Switcher,
        now: i64,
        commands: &mut Vec<Command>,
        out: &mut Vec<RuleOut>,
    ) {
        let mut st = self.store.rule_state(rule.id).unwrap_or_default();
        // the latest moment due by now (earlier missed ones fold into it)
        let mut from = st.last_due.unwrap_or(now - GRACE_MS);
        let mut due = None;
        for _ in 0..1000 {
            match next_due(&rule.when, place, from) {
                Some(d) if d <= now => {
                    due = Some(d);
                    from = d;
                }
                _ => break,
            }
        }
        let Some(due) = due else { return };
        st.last_due = Some(due);
        let _ = self.store.set_rule_state(rule.id, &st);
        if now - due > GRACE_MS {
            self.skip(rule, "missed while the Hub was off", now, out);
        } else if paused {
            self.skip(rule, "paused", now, out);
        } else {
            self.act(rule, place, sw, now, commands, out);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn sensor(
        &self,
        rule: &Rule,
        place: &Place,
        paused: bool,
        sw: &mut Switcher,
        now: i64,
        commands: &mut Vec<Command>,
        out: &mut Vec<RuleOut>,
    ) {
        let When::Sensor {
            device,
            kind,
            below,
            level,
            rest_h,
            hours,
        } = &rule.when
        else {
            return;
        };
        let Some((value, at)) = self.store.latest_reading(device, *kind).ok().flatten() else {
            return;
        };
        if now - at > STALE_MS {
            return;
        }
        // a reading from before the switch last changed (a hand run, say)
        // doesn't show what that did yet
        if self
            .store
            .last_switched(&rule.switch)
            .ok()
            .flatten()
            .is_some_and(|c| at <= c)
        {
            return;
        }
        let mut st = self.store.rule_state(rule.id).unwrap_or_default();
        let past = if *below {
            value < *level
        } else {
            value > *level
        };
        if !past {
            if st.strikes > 0 {
                st.strikes = 0;
                let _ = self.store.set_rule_state(rule.id, &st);
            }
            return;
        }
        if paused || sw.is_on(&rule.switch) {
            return;
        }
        if st
            .last_fired
            .is_some_and(|f| now - f < i64::from(*rest_h) * HOUR)
        {
            return;
        }
        if let Some(((ah, am), (bh, bm))) = hours {
            let m = local_minutes(place, now);
            let (a, b) = (
                u16::from(*ah) * 60 + u16::from(*am),
                u16::from(*bh) * 60 + u16::from(*bm),
            );
            let inside = if a <= b {
                a <= m && m < b
            } else {
                m >= a || m < b
            };
            if !inside {
                return;
            }
        }
        if !self.act(rule, place, sw, now, commands, out) {
            // skipped: rest anyway, so the reason is said once, not every second
            st.last_fired = Some(now);
            let _ = self.store.set_rule_state(rule.id, &st);
            return;
        }
        st.last_fired = Some(now);
        st.strikes += 1;
        let _ = self.store.set_rule_state(rule.id, &st);
        if st.strikes >= STRIKES {
            let valve = self
                .store
                .switch_info(&rule.switch)
                .ok()
                .flatten()
                .is_some_and(|i| i.kind == SwitchKind::Valve);
            let reason = format!(
                "{} {STRIKES} times, {} didn't {}: check the {} or the sensor",
                if valve { "Watered" } else { "Switched on" },
                kind.name(),
                if *below { "rise" } else { "fall" },
                if valve { "valve" } else { "switch" },
            );
            let _ = self.store.set_paused(rule.id, true, Some(reason.clone()));
            out.push(RuleOut::Paused {
                rule: rule.id,
                reason,
            });
        }
    }

    /// Switch for a rule; whether it switched.
    fn act(
        &self,
        rule: &Rule,
        place: &Place,
        sw: &mut Switcher,
        now: i64,
        commands: &mut Vec<Command>,
        out: &mut Vec<RuleOut>,
    ) -> bool {
        let who = Who::Rule(rule.name.clone());
        let result = match &rule.action {
            Action::On { .. } if sw.is_on(&rule.switch) => {
                self.skip(rule, "already on", now, out);
                return false;
            }
            Action::Off if !sw.is_on(&rule.switch) => {
                self.skip(rule, "already off", now, out);
                return false;
            }
            Action::On { until } => {
                let ends = until.as_ref().and_then(|u| end_of(u, place, now));
                if until.is_some() && ends.is_none() {
                    // never on without its end
                    self.skip(
                        rule,
                        "no end time: sunrise and sunset need the garden's place",
                        now,
                        out,
                    );
                    return false;
                }
                sw.request_until(&rule.switch, true, ends, who, now)
            }
            Action::Off => sw.request_until(&rule.switch, false, None, who, now),
        };
        match result {
            Ok(c) => {
                commands.extend(c);
                let _ = self.store.log_rule(&RuleEvent {
                    rule: rule.id,
                    at: now,
                    outcome: Outcome::Switched,
                });
                out.push(RuleOut::Fired { rule: rule.id });
                true
            }
            Err(_) => {
                self.skip(rule, "couldn't switch it", now, out);
                false
            }
        }
    }

    /// A switch didn't answer: a rule that switched it in the last few
    /// seconds says so.
    pub fn no_answer(&self, device: &str, now: i64) -> Vec<RuleOut> {
        let mut out = Vec::new();
        for rule in self.store.rules().unwrap_or_default() {
            if rule.switch != device {
                continue;
            }
            let recent = self
                .store
                .rule_events(rule.id, now - NO_ANSWER_WINDOW_MS, now)
                .unwrap_or_default();
            if recent
                .last()
                .is_some_and(|e| e.outcome == Outcome::Switched)
            {
                self.skip(&rule, "no answer", now, &mut out);
            }
        }
        out
    }

    fn skip(&self, rule: &Rule, reason: &str, now: i64, out: &mut Vec<RuleOut>) {
        let _ = self.store.log_rule(&RuleEvent {
            rule: rule.id,
            at: now,
            outcome: Outcome::Skipped {
                reason: reason.into(),
            },
        });
        out.push(RuleOut::Skipped {
            rule: rule.id,
            reason: reason.into(),
        });
    }
}
