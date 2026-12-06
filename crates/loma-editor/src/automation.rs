//! Automations on the Loma Hub as Loma shows them: the Hub's rule shapes
//! (mirrored, same JSON) and how they read in a sentence.

use loma_core::model::GeoPoint;
use loma_core::units::UnitSystem;
use serde::{Deserialize, Serialize};

use crate::sensors::format_reading;
use crate::strings::EN;

pub type Hm = (u8, u8);

/// Short day names, Monday first (the Hub's days are 1 = Monday … 7).
pub const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WhenView {
    Time {
        times: Vec<Hm>,
        days: Vec<u8>,
    },
    Sensor {
        device: String,
        kind: String,
        below: bool,
        level: f64,
        rest_h: u32,
        hours: Option<(Hm, Hm)>,
    },
    Sun {
        /// "sunrise" or "sunset"
        event: String,
        offset_min: i32,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum UntilView {
    Minutes { minutes: u32 },
    Time { at: Hm },
    Sun { event: String, offset_min: i32 },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ActionView {
    On { until: Option<UntilView> },
    Off,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum OutcomeView {
    Switched,
    Skipped { reason: String },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RuleEventView {
    pub at: i64,
    pub outcome: OutcomeView,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RuleView {
    #[serde(default)]
    pub id: i64,
    pub name: String,
    pub switch: String,
    pub when: WhenView,
    pub action: ActionView,
    #[serde(default)]
    pub paused: bool,
    #[serde(default)]
    pub paused_reason: Option<String>,
    /// When it's next due (time and sun rules), from the Hub.
    #[serde(default, skip_serializing)]
    pub next: Option<i64>,
    #[serde(default, skip_serializing)]
    pub last: Option<RuleEventView>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PlaceView {
    pub time_zone: Option<String>,
    pub location: Option<GeoPoint>,
}

/// "6:00", "18:30".
pub fn hm(t: Hm) -> String {
    format!("{}:{:02}", t.0, t.1)
}

/// "6:00, 18:30" (also "6.00", "0600", "6") as times; None if any is wrong.
pub fn parse_times(text: &str) -> Option<Vec<Hm>> {
    let mut out = Vec::new();
    for part in text
        .split([',', ';'])
        .map(str::trim)
        .filter(|p| !p.is_empty())
    {
        let (h, m) = match part.split_once([':', '.']) {
            Some((h, m)) => (h.trim().parse().ok()?, m.trim().parse().ok()?),
            None if part.len() == 4 => (part[..2].parse().ok()?, part[2..].parse().ok()?),
            None => (part.parse().ok()?, 0),
        };
        if h > 23 || m > 59 {
            return None;
        }
        out.push((h, m));
    }
    out.sort();
    out.dedup();
    (!out.is_empty()).then_some(out)
}

fn and_list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} {} {last}", rest.join(", "), EN.auto_and),
    }
}

fn sun(event: &str, offset_min: i32) -> String {
    let name = if event == "sunrise" {
        EN.auto_sunrise
    } else {
        EN.auto_sunset
    };
    match offset_min {
        0 => name.to_string(),
        m if m < 0 => format!("{name} − {} min", -m),
        m => format!("{name} + {m} min"),
    }
}

/// When a rule runs, as a sentence: "Every day 6:00", "Mon, Wed and Fri
/// 6:00 and 18:00", "Moisture below 30%, at most every 6 h, 5:00–9:00",
/// "Sunset − 15 min".
pub fn describe_when(when: &WhenView, units: UnitSystem) -> String {
    match when {
        WhenView::Time { times, days } => {
            let mut days = days.clone();
            days.sort();
            days.dedup();
            let on = if days.is_empty() || days.len() == 7 {
                EN.auto_every_day.to_string()
            } else {
                and_list(
                    &days
                        .iter()
                        .filter_map(|d| DAYS.get((*d as usize).wrapping_sub(1)))
                        .map(|d| d.to_string())
                        .collect::<Vec<_>>(),
                )
            };
            let at = and_list(&times.iter().map(|t| hm(*t)).collect::<Vec<_>>());
            format!("{on} {at}")
        }
        WhenView::Sensor {
            kind,
            below,
            level,
            rest_h,
            hours,
            ..
        } => {
            let mut name = kind.clone();
            if let Some(f) = name.get_mut(..1) {
                f.make_ascii_uppercase();
            }
            let dir = if *below { EN.auto_below } else { EN.auto_above };
            let mut s = format!(
                "{name} {dir} {}, at most every {rest_h} h",
                format_reading(kind, *level, units)
            );
            if let Some((a, b)) = hours {
                s.push_str(&format!(", {}–{}", hm(*a), hm(*b)));
            }
            s
        }
        WhenView::Sun { event, offset_min } => sun(event, *offset_min),
    }
}

/// What a rule does: "Water for 10 min", "On for 30 min", "On until 23:00",
/// "On until sunrise", "On", "Off".
pub fn describe_action(action: &ActionView, kind: &str) -> String {
    match action {
        ActionView::Off => EN.auto_off.to_string(),
        ActionView::On { until: None } => EN.auto_on.to_string(),
        ActionView::On {
            until: Some(UntilView::Minutes { minutes }),
        } => {
            let what = if kind == "valve" {
                EN.auto_water_for
            } else {
                EN.auto_on_for
            };
            format!("{what} {minutes} min")
        }
        ActionView::On {
            until: Some(UntilView::Time { at }),
        } => format!("{} {}", EN.auto_on_until, hm(*at)),
        ActionView::On {
            until: Some(UntilView::Sun { event, offset_min }),
        } => format!(
            "{} {}",
            EN.auto_on_until,
            sun(event, *offset_min).to_lowercase()
        ),
    }
}

/// Whether the open design's time zone or place differs from the Hub's,
/// so Loma can offer to use the design's. A design with neither offers
/// nothing.
pub fn place_differs(
    hub: &PlaceView,
    design_zone: Option<&str>,
    design_loc: Option<GeoPoint>,
) -> bool {
    if design_zone.is_none() && design_loc.is_none() {
        return false;
    }
    let zone = design_zone.is_some() && hub.time_zone.as_deref() != design_zone;
    let loc = match (hub.location, design_loc) {
        (_, None) => false,
        (None, Some(_)) => true,
        (Some(a), Some(b)) => (a.lat - b.lat).abs() > 0.01 || (a.lon - b.lon).abs() > 0.01,
    };
    zone || loc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn describe_when_reads_like_a_sentence() {
        let m = UnitSystem::Metric;
        let t = |times: Vec<Hm>, days: Vec<u8>| WhenView::Time { times, days };
        assert_eq!(describe_when(&t(vec![(6, 0)], vec![]), m), "Every day 6:00");
        assert_eq!(
            describe_when(&t(vec![(6, 0), (18, 30)], vec![5, 1, 3]), m),
            "Mon, Wed and Fri 6:00 and 18:30"
        );
        assert_eq!(
            describe_when(&t(vec![(7, 5)], (1..=7).collect()), m),
            "Every day 7:05"
        );
        let sensor = WhenView::Sensor {
            device: "soil".into(),
            kind: "moisture".into(),
            below: true,
            level: 30.0,
            rest_h: 6,
            hours: Some(((5, 0), (9, 0))),
        };
        assert_eq!(
            describe_when(&sensor, m),
            "Moisture below 30%, at most every 6 h, 5:00–9:00"
        );
        let hot = WhenView::Sensor {
            device: "t".into(),
            kind: "temperature".into(),
            below: false,
            level: 30.0,
            rest_h: 2,
            hours: None,
        };
        assert_eq!(
            describe_when(&hot, UnitSystem::Imperial),
            "Temperature above 86 °F, at most every 2 h"
        );
        let sunset = |offset_min| WhenView::Sun {
            event: "sunset".into(),
            offset_min,
        };
        assert_eq!(describe_when(&sunset(-15), m), "Sunset − 15 min");
        assert_eq!(describe_when(&sunset(0), m), "Sunset");
        assert_eq!(describe_when(&sunset(20), m), "Sunset + 20 min");
    }

    #[test]
    fn describe_action_says_what_happens() {
        let on = |until| ActionView::On { until };
        assert_eq!(
            describe_action(&on(Some(UntilView::Minutes { minutes: 10 })), "valve"),
            "Water for 10 min"
        );
        assert_eq!(
            describe_action(&on(Some(UntilView::Minutes { minutes: 30 })), "light"),
            "On for 30 min"
        );
        assert_eq!(
            describe_action(&on(Some(UntilView::Time { at: (23, 0) })), "light"),
            "On until 23:00"
        );
        assert_eq!(
            describe_action(
                &on(Some(UntilView::Sun {
                    event: "sunrise".into(),
                    offset_min: 0
                })),
                "light"
            ),
            "On until sunrise"
        );
        assert_eq!(describe_action(&on(None), "plug"), "On");
        assert_eq!(describe_action(&ActionView::Off, "plug"), "Off");
    }

    #[test]
    fn place_differs_only_when_the_design_has_one() {
        let ams = GeoPoint {
            lat: 52.37,
            lon: 4.9,
        };
        let hub = PlaceView {
            time_zone: Some("Europe/Amsterdam".into()),
            location: Some(ams),
        };
        assert!(!place_differs(&hub, Some("Europe/Amsterdam"), Some(ams)));
        assert!(!place_differs(
            &hub,
            Some("Europe/Amsterdam"),
            Some(GeoPoint {
                lat: 52.375,
                lon: 4.905
            })
        ));
        assert!(place_differs(&hub, Some("Australia/Sydney"), Some(ams)));
        assert!(place_differs(
            &hub,
            None,
            Some(GeoPoint {
                lat: 48.85,
                lon: 2.35
            })
        ));
        assert!(!place_differs(&hub, None, None));
        assert!(place_differs(
            &PlaceView::default(),
            Some("Europe/Amsterdam"),
            None
        ));
    }

    #[test]
    fn times_are_read_forgivingly() {
        assert_eq!(parse_times("6:00, 18:30"), Some(vec![(6, 0), (18, 30)]));
        assert_eq!(parse_times("18.30; 6"), Some(vec![(6, 0), (18, 30)]));
        assert_eq!(parse_times("0630"), Some(vec![(6, 30)]));
        assert_eq!(parse_times("25:00"), None);
        assert_eq!(parse_times(" "), None);
        assert_eq!(parse_times("noon"), None);
    }

    #[test]
    fn rules_read_the_hubs_json() {
        let json = r#"{"id":3,"name":"Morning","switch":"v",
          "when":{"type":"time","times":[[6,0]],"days":[]},
          "action":{"type":"on","until":{"type":"minutes","minutes":10}},
          "paused":false,"paused_reason":null,"next":123,
          "last":{"rule":3,"at":5,"outcome":{"type":"skipped","reason":"already on"}}}"#;
        let r: RuleView = serde_json::from_str(json).unwrap();
        assert_eq!(r.id, 3);
        assert_eq!(r.next, Some(123));
        assert_eq!(
            r.last.unwrap().outcome,
            OutcomeView::Skipped {
                reason: "already on".into()
            }
        );
    }
}
