//! Automations: what a rule watches (a time, a sensor, the sun) and what it
//! does to one switch. Rules are made in Loma, kept here and run by the
//! Automator. Times are the garden's local wall clock, (hour, minute).

use loma_core::model::GeoPoint;
use serde::{Deserialize, Serialize};

use crate::store::{ReadingKind, Store, SwitchKind};

/// At most this many rules.
pub const MAX_RULES: usize = 50;
/// Valve runs, as by hand (minutes).
pub const VALVE_MAX_MIN: u32 = 120;
/// Plugs, lights and other, switched by a rule (minutes).
pub const OTHER_MAX_MIN: u32 = 24 * 60;

pub type Hm = (u8, u8);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SunEvent {
    Sunrise,
    Sunset,
}

/// When a rule fires.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum When {
    /// At these local times, on these days (1 = Monday … 7 = Sunday; none =
    /// every day).
    Time { times: Vec<Hm>, days: Vec<u8> },
    /// When a device's reading is past a level, resting between firings and
    /// only within `hours` (from, to), if given.
    Sensor {
        device: String,
        kind: ReadingKind,
        below: bool,
        level: f64,
        rest_h: u32,
        hours: Option<(Hm, Hm)>,
    },
    /// At sunrise or sunset, plus or minus minutes.
    Sun { event: SunEvent, offset_min: i32 },
}

/// When a rule's "on" ends.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Until {
    Minutes { minutes: u32 },
    Time { at: Hm },
    Sun { event: SunEvent, offset_min: i32 },
}

/// What a rule does to its switch.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Action {
    On { until: Option<Until> },
    Off,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rule {
    #[serde(default)]
    pub id: i64,
    pub name: String,
    pub switch: String,
    pub when: When,
    pub action: Action,
    #[serde(default)]
    pub paused: bool,
    #[serde(default)]
    pub paused_reason: Option<String>,
}

/// What the Automator remembers about a rule between ticks and restarts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RuleState {
    pub last_fired: Option<i64>,
    /// Firings in a row without the reading recovering (sensor rules).
    pub strikes: u8,
    /// The last time/sun moment dealt with (fired, skipped or missed).
    pub last_due: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Outcome {
    Switched,
    Skipped { reason: String },
}

/// One firing (or skip) of a rule.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleEvent {
    pub rule: i64,
    pub at: i64,
    pub outcome: Outcome,
}

/// The garden's time zone and place, for local times and the sun.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Place {
    pub time_zone: Option<String>,
    pub location: Option<GeoPoint>,
}

/// Whether a rule needs the garden's place (sunrise or sunset).
pub fn uses_sun(rule: &Rule) -> bool {
    matches!(rule.when, When::Sun { .. })
        || matches!(
            rule.action,
            Action::On {
                until: Some(Until::Sun { .. })
            }
        )
}

fn hm_ok((h, m): Hm) -> bool {
    h < 24 && m < 60
}

/// Whether a rule can be kept and run: a real switch, a valve always
/// timed, times and readings that exist, and room for it.
pub fn validate(rule: &Rule, store: &Store) -> Result<(), String> {
    let name = rule.name.trim();
    if name.is_empty() || name.chars().count() > 60 {
        return Err("give the automation a name (up to 60 letters)".into());
    }
    let Some(sw) = store.switch_info(&rule.switch).ok().flatten() else {
        return Err("pick a switch".into());
    };
    let rules = store.rules().map_err(|e| e.to_string())?;
    if uses_sun(rule) && store.place().map_err(|e| e.to_string())?.location.is_none() {
        return Err("sunrise and sunset need the garden's place: set it first".into());
    }
    if matches!(rule.when, When::Sensor { .. }) && rule.action == Action::Off {
        return Err("a sensor automation switches on; switch off with a time".into());
    }
    if rule.id == 0 && rules.len() >= MAX_RULES {
        return Err(format!("at most {MAX_RULES} automations"));
    }
    match &rule.when {
        When::Time { times, days } => {
            if times.is_empty() || !times.iter().all(|t| hm_ok(*t)) {
                return Err("pick a time".into());
            }
            if !days.iter().all(|d| (1..=7).contains(d)) {
                return Err("pick days of the week".into());
            }
        }
        When::Sensor {
            device,
            kind,
            level,
            rest_h,
            hours,
            ..
        } => {
            let has = store
                .devices()
                .map_err(|e| e.to_string())?
                .into_iter()
                .any(|d| &d.id == device && d.readings.contains(kind));
            if !has {
                return Err(format!("that device doesn't report {}", kind.name()));
            }
            if !level.is_finite() {
                return Err("pick a level".into());
            }
            if !(1..=168).contains(rest_h) {
                return Err("rest between 1 hour and a week".into());
            }
            if let Some((a, b)) = hours
                && !(hm_ok(*a) && hm_ok(*b))
            {
                return Err("pick hours".into());
            }
        }
        When::Sun { offset_min, .. } => {
            if offset_min.abs() > 180 {
                return Err("up to 3 hours before or after".into());
            }
        }
    }
    let max = if sw.kind == SwitchKind::Valve {
        VALVE_MAX_MIN
    } else {
        OTHER_MAX_MIN
    };
    match &rule.action {
        Action::Off if sw.kind == SwitchKind::Valve => {
            Err("valves close by themselves when their time is up".into())
        }
        Action::Off => Ok(()),
        Action::On { until } => match until {
            Some(Until::Minutes { minutes }) if (1..=max).contains(minutes) => Ok(()),
            Some(Until::Minutes { .. }) => Err(format!("between 1 and {max} minutes")),
            _ if sw.kind == SwitchKind::Valve => Err("a valve needs minutes".into()),
            Some(Until::Time { at }) if !hm_ok(*at) => Err("pick a time".into()),
            Some(Until::Sun { offset_min, .. }) if offset_min.abs() > 180 => {
                Err("up to 3 hours before or after".into())
            }
            _ => Ok(()),
        },
    }
}
