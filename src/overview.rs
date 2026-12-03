//! Period overview for the dashboard: lifetime figures for each session,
//! hourly activity and the typical input by request number. Everything is
//! derived from the index; no journal is read and nothing is persisted.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::index::{Request, Session};

/// A pause between two consecutive requests longer than this is idle time
/// and is excluded from a session's active time.
pub const IDLE_GAP_MS: i64 = 15 * 60_000;
/// The typical-input curve shows a request number only when at least this
/// many sessions reached it, so a single long session does not draw it.
pub const CURVE_MIN_SESSIONS: usize = 10;
const HOUR_MS: i64 = 3_600_000;

/// Request numbers sampled by the typical-input curve: every request up to
/// 20, then progressively sparser steps up to 1,000.
pub fn curve_ordinals() -> Vec<usize> {
    let mut ordinals: Vec<usize> = (1..=20).collect();
    ordinals.extend((25..=100).step_by(5));
    ordinals.extend((110..=200).step_by(10));
    ordinals.extend((225..=500).step_by(25));
    ordinals.extend((550..=1000).step_by(50));
    ordinals
}

/// Linear-interpolated quantile of an ascending slice.
pub fn quantile(sorted: &[i64], q: f64) -> Option<f64> {
    let last = sorted.len().checked_sub(1)?;
    let at = q.clamp(0.0, 1.0) * last as f64;
    let low = at.floor() as usize;
    let high = at.ceil() as usize;
    let fraction = at - low as f64;
    Some(sorted[low] as f64 + (sorted[high] - sorted[low]) as f64 * fraction)
}

/// Time between consecutive dated requests, counting only pauses no longer
/// than [`IDLE_GAP_MS`]. Undated requests are skipped. Fewer than two dated
/// requests give no measurement.
pub fn active_ms(requests: &[Request]) -> Option<i64> {
    let mut dated = requests.iter().filter_map(|request| request.at);
    let mut previous = dated.next()?;
    let mut total = None;
    for at in dated {
        let gap = at - previous;
        if gap >= 0 {
            total = Some(total.unwrap_or(0) + if gap <= IDLE_GAP_MS { gap } else { 0 });
        }
        previous = at;
    }
    total
}

/// The number of the last request before the first compaction that has
/// requests on both sides, and the time from the first request to it.
pub fn first_compaction(requests: &[Request], compactions: &[i64]) -> Option<(usize, Option<i64>)> {
    let before = compactions
        .iter()
        .map(|marker| requests.partition_point(|request| request.offset < *marker))
        .find(|after| *after > 0 && *after < requests.len())?;
    let elapsed = match (requests[0].at, requests[before - 1].at) {
        (Some(start), Some(end)) if end >= start => Some(end - start),
        _ => None,
    };
    Some((before, elapsed))
}

/// Quartiles of the reported input at each sampled request number across
/// sessions that reached it.
pub fn input_curve(series: &[Vec<i64>]) -> Vec<Value> {
    let mut points = Vec::new();
    for n in curve_ordinals() {
        let mut inputs: Vec<i64> = series
            .iter()
            .filter_map(|inputs| inputs.get(n - 1).copied())
            .collect();
        if inputs.len() < CURVE_MIN_SESSIONS {
            break;
        }
        inputs.sort_unstable();
        points.push(json!({
            "n": n,
            "sessions": inputs.len(),
            "p25": quantile(&inputs, 0.25).map(f64::round),
            "median": quantile(&inputs, 0.5).map(f64::round),
            "p75": quantile(&inputs, 0.75).map(f64::round),
        }));
    }
    points
}

/// Requests, input and output per UTC hour and client, for dated requests
/// inside `[since, until]` (or every dated request without `since`).
#[derive(Default)]
pub struct Activity {
    hours: BTreeMap<(i64, &'static str), (i64, i64, i64)>,
}

impl Activity {
    pub fn add(
        &mut self,
        client: &'static str,
        requests: &[Request],
        since: Option<i64>,
        until: i64,
    ) {
        for request in requests {
            let Some(at) = request.at else { continue };
            if since.is_some_and(|since| at < since) || at > until {
                continue;
            }
            let hour = at.div_euclid(HOUR_MS) * HOUR_MS;
            let entry = self.hours.entry((hour, client)).or_default();
            entry.0 += 1;
            entry.1 += request.usage.input;
            entry.2 += request.usage.output;
        }
    }

    pub fn json(&self) -> Value {
        json!(
            self.hours
                .iter()
                .map(|((hour, client), (requests, input, output))| {
                    json!([hour, client, requests, input, output])
                })
                .collect::<Vec<_>>()
        )
    }
}

/// Lifetime figures of one session. Period fields count only requests
/// timestamped inside the period, as on Sessions.
pub fn session_figures(
    session: &Session,
    requests: &[Request],
    compactions: &[i64],
    since: Option<i64>,
    until: Option<i64>,
) -> Value {
    let inputs: Vec<i64> = requests.iter().map(|request| request.usage.input).collect();
    let sum_input: i64 = inputs.iter().sum();
    let sum_output: i64 = requests.iter().map(|request| request.usage.output).sum();
    let in_period = |request: &&Request| {
        since.is_none_or(|since| {
            request
                .at
                .is_some_and(|at| at >= since && until.is_none_or(|until| at <= until))
        })
    };
    let period: Vec<&Request> = requests.iter().filter(in_period).collect();
    let cached: i64 = period.iter().filter_map(|r| r.usage.cached).sum();
    let eligible: i64 = period
        .iter()
        .filter(|r| r.usage.cached.is_some())
        .map(|r| r.usage.input)
        .sum();
    let dated: Vec<i64> = requests.iter().filter_map(|request| request.at).collect();
    let request_span = match (dated.first(), dated.last()) {
        (Some(first), Some(last)) if last >= first => Some(last - first),
        _ => None,
    };
    let peak_request = inputs
        .iter()
        .enumerate()
        .max_by_key(|(i, input)| (**input, std::cmp::Reverse(*i)))
        .map(|(i, _)| i + 1);
    let first = first_compaction(requests, compactions);
    json!({
        "requests": requests.len(),
        "first": inputs.first(),
        "peak": inputs.iter().max(),
        "peakRequest": peak_request,
        "sumInput": sum_input,
        "sumOutput": sum_output,
        "compactions": session.compactions,
        "firstCompaction": first.map(|(n, elapsed)| json!({
            "n": n,
            "elapsedMs": elapsed,
            "activeMs": active_ms(&requests[..n]),
        })),
        "span": match (session.started, session.ended) {
            (Some(start), Some(end)) if end >= start => Some(end - start),
            _ => None,
        },
        "requestSpan": request_span,
        "activeMs": active_ms(requests),
        "periodUsage": {
            "requests": period.len(),
            "input": period.iter().map(|r| r.usage.input).sum::<i64>(),
            "output": period.iter().map(|r| r.usage.output).sum::<i64>(),
            "cached": cached,
            "cacheEligibleInput": eligible,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::journal::Usage;

    fn request(offset: i64, at: Option<i64>, input: i64) -> Request {
        Request {
            sample: offset.to_string(),
            offset,
            at,
            model: None,
            usage: Usage {
                input,
                cached: Some(input / 2),
                output: 10,
            },
        }
    }

    #[test]
    fn quantiles_interpolate_between_ranks() {
        assert_eq!(quantile(&[], 0.5), None);
        assert_eq!(quantile(&[7], 0.25), Some(7.0));
        assert_eq!(quantile(&[1, 2, 3, 4], 0.5), Some(2.5));
        assert_eq!(quantile(&[10, 20, 30, 40, 50], 0.25), Some(20.0));
    }

    #[test]
    fn active_time_skips_idle_pauses_and_undated_requests() {
        let min = 60_000;
        let requests = [
            request(1, Some(0), 1),
            request(2, Some(5 * min), 1),
            request(3, None, 1),
            request(4, Some(5 * min + IDLE_GAP_MS), 1),
            request(5, Some(5 * min + IDLE_GAP_MS + 1 + IDLE_GAP_MS), 1),
        ];
        assert_eq!(active_ms(&requests), Some(5 * min + IDLE_GAP_MS));
        assert_eq!(active_ms(&requests[..1]), None);
    }

    #[test]
    fn first_compaction_needs_requests_on_both_sides() {
        let requests = [
            request(10, Some(1_000), 100),
            request(20, Some(4_000), 200),
            request(40, Some(9_000), 50),
        ];
        // A marker before the first request has nothing before it.
        assert_eq!(
            first_compaction(&requests, &[5, 30]),
            Some((2, Some(3_000)))
        );
        assert_eq!(first_compaction(&requests, &[50]), None);
        assert_eq!(first_compaction(&requests, &[]), None);
    }

    #[test]
    fn curve_stops_below_the_minimum_session_count() {
        // Ten sessions reach request 2, nine reach request 3.
        let mut series: Vec<Vec<i64>> = (1..=9).map(|k| vec![k * 10, k * 20, k * 30]).collect();
        series.push(vec![100, 200]);
        series.push(vec![110]);
        let curve = input_curve(&series);
        assert_eq!(curve.len(), 2);
        assert_eq!(curve[0]["n"], 1);
        assert_eq!(curve[0]["sessions"], 11);
        assert_eq!(curve[0]["median"], 60.0);
        assert_eq!(curve[0]["p25"], 35.0);
        assert_eq!(curve[1]["sessions"], CURVE_MIN_SESSIONS);
        assert_eq!(curve[1]["median"], 110.0);
    }

    #[test]
    fn activity_buckets_dated_requests_in_the_period_by_hour() {
        let mut activity = Activity::default();
        let requests = [
            request(1, Some(HOUR_MS - 1), 5),
            request(2, Some(HOUR_MS), 7),
            request(3, Some(HOUR_MS + 10), 9),
            request(4, None, 100),
            request(5, Some(3 * HOUR_MS), 100),
        ];
        activity.add("claude", &requests, Some(10), 2 * HOUR_MS);
        assert_eq!(
            activity.json(),
            json!([[0, "claude", 1, 5, 10], [HOUR_MS, "claude", 2, 16, 20]])
        );
    }
}
