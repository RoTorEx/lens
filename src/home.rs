//! Home: every session active in a period, in 15-minute slots.
//!
//! The page adds the slots up itself, so a total, a chart and the table can
//! only differ if they count different sessions.

use std::collections::BTreeMap;

use chrono::{DateTime, Days, Local, NaiveTime, TimeZone, Utc};
use serde_json::{Value, json};

use crate::index::Request;
use crate::overview::IDLE_GAP_MS;

pub const SLOT_MS: i64 = 15 * 60_000;

/// The first request numbers of the context curve: dense at the start.
pub fn ordinals() -> impl Iterator<Item = usize> {
    (1..20).step_by(2).chain((21..=301).step_by(4))
}

/// Local midnight at the start of a period of whole days ending today.
/// `None` means all history.
pub fn period_start(period: &str, now: i64) -> Option<i64> {
    let days = match period {
        "today" => 0,
        "30d" => 29,
        "all" => return None,
        _ => 6,
    };
    let now: DateTime<Local> = Utc
        .timestamp_millis_opt(now)
        .single()?
        .with_timezone(&Local);
    let day = now.date_naive().checked_sub_days(Days::new(days))?;
    let midnight = day.and_time(NaiveTime::MIN);
    // A clock change can remove midnight; the next hour then starts the day.
    Local
        .from_local_datetime(&midnight)
        .earliest()
        .or_else(|| {
            Local
                .from_local_datetime(&(midnight + chrono::TimeDelta::hours(1)))
                .earliest()
        })
        .map(|start| start.timestamp_millis())
}

#[derive(Default)]
struct Slot {
    input: i64,
    cached: i64,
    /// Input whose cache share the log records.
    known: i64,
    requests: i64,
    cuts: i64,
    active: i64,
}

/// Request times without gaps: an undated request takes the time before it.
pub fn times(requests: &[Request], fallback: Option<i64>) -> Vec<i64> {
    let mut last = requests
        .iter()
        .find_map(|request| request.at)
        .or(fallback)
        .unwrap_or_default();
    requests
        .iter()
        .map(|request| {
            last = request.at.unwrap_or(last);
            last
        })
        .collect()
}

/// What the numbers in a slot row mean. `known` is the input whose cache share
/// the log records; `active` is milliseconds without pauses.
/// `sub` is the part of `burn` that subagents read, `subs` how many started.
pub const SLOT_FIELDS: [&str; 9] = [
    "at", "burn", "cached", "known", "requests", "cuts", "active", "sub", "subs",
];

/// Rows in the order of [`SLOT_FIELDS`], from `since` on.
pub fn slots(
    requests: &[Request],
    times: &[i64],
    cuts: &[usize],
    since: Option<i64>,
) -> Vec<Value> {
    let mut slots = BTreeMap::<i64, Slot>::new();
    for (i, (request, &at)) in requests.iter().zip(times).enumerate() {
        if since.is_some_and(|since| at < since) {
            continue;
        }
        let slot = slots.entry(at.div_euclid(SLOT_MS) * SLOT_MS).or_default();
        slot.input += request.usage.input;
        if let Some(cached) = request.usage.cached {
            slot.cached += cached;
            slot.known += request.usage.input;
        }
        slot.requests += 1;
        slot.cuts += i64::from(cuts.binary_search(&i).is_ok());
        if let Some(gap) = i.checked_sub(1).map(|before| at - times[before]) {
            slot.active += if (0..=IDLE_GAP_MS).contains(&gap) {
                gap
            } else {
                0
            };
        }
    }
    slots
        .into_iter()
        .map(|(start, slot)| {
            json!([
                start,
                slot.input,
                slot.cached,
                slot.known,
                slot.requests,
                slot.cuts,
                slot.active,
                0,
                0
            ])
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::journal::Usage;

    fn request(at: Option<i64>, input: i64, cached: Option<i64>) -> Request {
        Request {
            sample: String::new(),
            offset: 0,
            at,
            model: None,
            usage: Usage {
                input,
                cached,
                output: 0,
            },
        }
    }

    #[test]
    fn slots_add_up_and_keep_undated_requests() {
        let requests = [
            request(Some(SLOT_MS), 10, Some(4)),
            request(None, 20, None),
            request(Some(2 * SLOT_MS - 1), 30, Some(30)),
            request(Some(5 * SLOT_MS), 40, Some(0)),
        ];
        let times = times(&requests, None);
        let rows = slots(&requests, &times, &[3], None);
        assert_eq!(rows.len(), 2);
        assert_eq!(
            rows[0],
            json!([SLOT_MS, 60, 34, 40, 3, 0, SLOT_MS - 1, 0, 0])
        );
        // The long gap before the last request is not work.
        assert_eq!(rows[1], json!([5 * SLOT_MS, 40, 0, 40, 1, 1, 0, 0, 0]));
        assert_eq!(
            slots(&requests, &times, &[3], Some(2 * SLOT_MS)).len(),
            1,
            "requests before the period are not counted"
        );
    }

    #[test]
    fn a_period_starts_at_local_midnight() {
        let now = Utc::now().timestamp_millis();
        let start = period_start("7d", now).unwrap();
        let local = Utc
            .timestamp_millis_opt(start)
            .unwrap()
            .with_timezone(&Local);
        assert!(local.time() <= NaiveTime::from_hms_opt(1, 0, 0).unwrap());
        assert!((6 * 86_400_000 - 3_700_000..7 * 86_400_000 + 3_700_000).contains(&(now - start)));
        assert_eq!(period_start("all", now), None);
        assert!(period_start("today", now).unwrap() <= now);
    }
}
