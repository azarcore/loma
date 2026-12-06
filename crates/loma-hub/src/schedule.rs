//! When a time or sun rule is next due, in the garden's own clock. Pure: the
//! caller passes the moment to search from (UTC ms).
//!
//! Daylight saving: a time in a skipped hour (2:30 on the spring-forward
//! night) happens when the clocks jump (3:00); a time in a repeated hour
//! happens once, the first time.

use jiff::civil::{Date, DateTime};
use jiff::tz::{AmbiguousOffset, TimeZone};
use jiff::{Timestamp, Zoned};
use loma_core::sun::sun_times;

use crate::rules::{Hm, Place, SunEvent, Until, When};

const MIN: i64 = 60_000;
const DAY: i64 = 24 * 60 * MIN;

fn zone(place: &Place) -> TimeZone {
    place
        .time_zone
        .as_deref()
        .and_then(|z| TimeZone::get(z).ok())
        .unwrap_or(TimeZone::UTC)
}

fn zoned(tz: &TimeZone, at: i64) -> Option<Zoned> {
    Some(Timestamp::from_millisecond(at).ok()?.to_zoned(tz.clone()))
}

/// The moment a local wall-clock time happens on a date.
fn instant(tz: &TimeZone, day: Date, (h, m): Hm) -> Option<i64> {
    let dt: DateTime = day.at(h as i8, m as i8, 0, 0);
    let ts = match tz.to_ambiguous_timestamp(dt).offset() {
        AmbiguousOffset::Unambiguous { offset } => offset.to_timestamp(dt).ok()?,
        // a repeated hour: the first time round
        AmbiguousOffset::Fold { before, .. } => before.to_timestamp(dt).ok()?,
        // a skipped hour: when the clocks jump
        AmbiguousOffset::Gap { after, .. } => {
            let early = after.to_timestamp(dt).ok()?;
            tz.following(early).next()?.timestamp()
        }
    };
    Some(ts.as_millisecond())
}

/// Local days around a moment: the day before through `ahead` days after.
fn days_around(tz: &TimeZone, at: i64, ahead: i64) -> Vec<Date> {
    let Some(today) = zoned(tz, at).map(|z| z.date()) else {
        return Vec::new();
    };
    (-1..=ahead)
        .filter_map(|d| today.checked_add(jiff::Span::new().days(d)).ok())
        .collect()
}

fn sun_moment(place: &Place, tz: &TimeZone, day: Date, event: SunEvent) -> Option<i64> {
    let loc = place.location?;
    let from = instant(tz, day, (0, 0))?;
    let to = instant(tz, day.tomorrow().ok()?, (0, 0))?;
    let (rise, set) = sun_times(loc, from as f64, to as f64);
    match event {
        SunEvent::Sunrise => rise,
        SunEvent::Sunset => set,
    }
    .map(|t| t as i64)
}

/// The first moment strictly after `after` that a time or sun rule is due;
/// None for sensor rules, sun rules without a place, or no sunrise/sunset
/// within two days (polar day and night).
pub fn next_due(when: &When, place: &Place, after: i64) -> Option<i64> {
    let tz = zone(place);
    let candidates: Vec<i64> = match when {
        When::Sensor { .. } => return None,
        When::Time { times, days } => days_around(&tz, after, 8)
            .into_iter()
            .filter(|d| {
                days.is_empty() || days.contains(&(d.weekday().to_monday_one_offset() as u8))
            })
            .flat_map(|d| {
                let tz = &tz;
                times.iter().filter_map(move |t| instant(tz, d, *t))
            })
            .collect(),
        When::Sun { event, offset_min } => {
            place.location?;
            days_around(&tz, after, 2)
                .into_iter()
                .filter_map(|d| sun_moment(place, &tz, d, *event))
                .map(|t| t + i64::from(*offset_min) * MIN)
                .collect()
        }
    };
    candidates.into_iter().filter(|&t| t > after).min()
}

/// When a rule's "on" that started at `started` ends; at most a day later.
pub fn end_of(until: &Until, place: &Place, started: i64) -> Option<i64> {
    let end = match until {
        Until::Minutes { minutes } => Some(started + i64::from(*minutes) * MIN),
        Until::Time { at } => next_due(
            &When::Time {
                times: vec![*at],
                days: vec![],
            },
            place,
            started,
        ),
        Until::Sun { event, offset_min } => next_due(
            &When::Sun {
                event: *event,
                offset_min: *offset_min,
            },
            place,
            started,
        ),
    }?;
    Some(end.min(started + DAY))
}

/// Minutes since local midnight (for a sensor rule's hours).
pub fn local_minutes(place: &Place, at: i64) -> u16 {
    zoned(&zone(place), at)
        .map(|z| z.hour() as u16 * 60 + z.minute() as u16)
        .unwrap_or(0)
}
