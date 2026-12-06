//! When time and sun rules are due, in the garden's own time.

use jiff::civil::date;
use jiff::tz::TimeZone;
use loma_core::model::GeoPoint;
use loma_hub::rules::{Place, SunEvent, Until, When};
use loma_hub::schedule::{end_of, local_minutes, next_due};

const MIN: i64 = 60_000;
const HOUR: i64 = 60 * MIN;

/// A UTC moment in ms.
fn utc(y: i16, m: i8, d: i8, h: i8, mi: i8) -> i64 {
    date(y, m, d)
        .at(h, mi, 0, 0)
        .to_zoned(TimeZone::UTC)
        .unwrap()
        .timestamp()
        .as_millisecond()
}

fn amsterdam() -> Place {
    Place {
        time_zone: Some("Europe/Amsterdam".into()),
        location: Some(GeoPoint {
            lat: 52.37,
            lon: 4.9,
        }),
    }
}

fn daily(times: Vec<(u8, u8)>) -> When {
    When::Time {
        times,
        days: vec![],
    }
}

#[test]
fn daily_time_is_local() {
    let p = amsterdam();
    let w = daily(vec![(6, 0)]);
    assert_eq!(
        next_due(&w, &p, utc(2026, 1, 10, 0, 0)),
        Some(utc(2026, 1, 10, 5, 0))
    );
    assert_eq!(
        next_due(&w, &p, utc(2026, 7, 10, 0, 0)),
        Some(utc(2026, 7, 10, 4, 0))
    );
    // strictly after: from 6:00 itself, the next is tomorrow
    assert_eq!(
        next_due(&w, &p, utc(2026, 1, 10, 5, 0)),
        Some(utc(2026, 1, 11, 5, 0))
    );
    // two times a day
    let w = daily(vec![(18, 0), (6, 0)]);
    assert_eq!(
        next_due(&w, &p, utc(2026, 1, 10, 5, 0)),
        Some(utc(2026, 1, 10, 17, 0))
    );
}

#[test]
fn chosen_days_only() {
    // 2026-01-12 is a Monday
    let w = When::Time {
        times: vec![(6, 0)],
        days: vec![1, 3, 5],
    };
    assert_eq!(
        next_due(&w, &amsterdam(), utc(2026, 1, 12, 5, 0)),
        Some(utc(2026, 1, 14, 5, 0))
    );
}

#[test]
fn spring_forward_runs_once_at_three() {
    // 2026-03-29: Amsterdam's clocks jump from 2:00 to 3:00 (01:00 UTC)
    let w = daily(vec![(2, 30)]);
    let first = next_due(&w, &amsterdam(), utc(2026, 3, 28, 23, 0)).unwrap();
    assert_eq!(first, utc(2026, 3, 29, 1, 0));
    assert_eq!(
        next_due(&w, &amsterdam(), first),
        Some(utc(2026, 3, 30, 0, 30))
    );
}

#[test]
fn fall_back_runs_once() {
    // 2026-10-25: Amsterdam's 2:00-3:00 happens twice; the first counts
    let w = daily(vec![(2, 30)]);
    let first = next_due(&w, &amsterdam(), utc(2026, 10, 24, 22, 0)).unwrap();
    assert_eq!(first, utc(2026, 10, 25, 0, 30));
    assert_eq!(
        next_due(&w, &amsterdam(), first),
        Some(utc(2026, 10, 26, 1, 30))
    );
}

#[test]
fn sunset_with_offset_uses_sun_times() {
    let p = amsterdam();
    let w = When::Sun {
        event: SunEvent::Sunset,
        offset_min: -15,
    };
    let day_start = utc(2026, 6, 20, 22, 0); // local midnight, 21 June
    let day_end = day_start + 24 * HOUR;
    let (_, set) = loma_core::sun::sun_times(p.location.unwrap(), day_start as f64, day_end as f64);
    let want = set.unwrap() as i64 - 15 * MIN;
    assert_eq!(next_due(&w, &p, day_start), Some(want));
    // Amsterdam's midsummer sunset is around 22:00 local (20:00 UTC)
    assert!((want - utc(2026, 6, 21, 19, 50)).abs() < 20 * MIN);

    let sydney = Place {
        time_zone: Some("Australia/Sydney".into()),
        location: Some(GeoPoint {
            lat: -33.87,
            lon: 151.21,
        }),
    };
    let rise = When::Sun {
        event: SunEvent::Sunrise,
        offset_min: 0,
    };
    // Sydney's winter sunrise is about 7:00 local (21:00 UTC the day before)
    let t = next_due(&rise, &sydney, utc(2026, 6, 20, 12, 0)).unwrap();
    assert!((t - utc(2026, 6, 20, 21, 0)).abs() < 20 * MIN);
}

#[test]
fn no_location_no_sun() {
    let p = Place {
        time_zone: Some("Europe/Amsterdam".into()),
        location: None,
    };
    let w = When::Sun {
        event: SunEvent::Sunset,
        offset_min: 0,
    };
    assert_eq!(next_due(&w, &p, 0), None);
    let polar = Place {
        time_zone: None,
        location: Some(GeoPoint {
            lat: 89.0,
            lon: 0.0,
        }),
    };
    assert_eq!(next_due(&w, &polar, utc(2026, 6, 21, 0, 0)), None);
}

#[test]
fn until_time_and_cap() {
    let p = amsterdam();
    let start = utc(2026, 6, 21, 19, 50);
    assert_eq!(
        end_of(&Until::Time { at: (23, 0) }, &p, start),
        Some(utc(2026, 6, 21, 21, 0))
    );
    assert_eq!(
        end_of(&Until::Minutes { minutes: 10 }, &p, start),
        Some(start + 10 * MIN)
    );
    assert_eq!(
        end_of(&Until::Minutes { minutes: 2000 }, &p, start),
        Some(start + 24 * HOUR)
    );
    let sunrise = Until::Sun {
        event: SunEvent::Sunrise,
        offset_min: 0,
    };
    let end = end_of(&sunrise, &p, start).unwrap();
    assert!(end > start && end < start + 12 * HOUR);
}

#[test]
fn no_zone_means_utc() {
    let w = daily(vec![(6, 0)]);
    assert_eq!(
        next_due(&w, &Place::default(), utc(2026, 1, 10, 0, 0)),
        Some(utc(2026, 1, 10, 6, 0))
    );
    assert_eq!(
        local_minutes(&Place::default(), utc(2026, 1, 10, 6, 30)),
        390
    );
    assert_eq!(local_minutes(&amsterdam(), utc(2026, 1, 10, 6, 30)), 450);
}
