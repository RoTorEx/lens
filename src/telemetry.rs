mod approval;
mod harness;
mod otlp;
pub mod record;
mod store;
mod view;

use std::collections::HashMap;
use std::path::Path;

use chrono::Utc;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub(crate) use view::{
    Activity, Recording, Report, Row, SESSION_TIMELINE, recent_recordings, recording_report,
    session_report_for, session_timing,
};
pub use view::{show_run, show_session};

use crate::index::Session;
use crate::journal::Client;

const OFFLINE_MS: i64 = 8_000;

pub(crate) fn recorded_session_keys(
    path: &Path,
) -> anyhow::Result<std::collections::HashSet<String>> {
    store::Store::existing(path)?.map_or_else(
        || Ok(Default::default()),
        |store| store.recorded_session_keys(),
    )
}

/// Harness labels known from recorded launches: the latest label per
/// recorded session key, and every label with its first launch and count.
/// A missing timing database yields no labels.
#[allow(clippy::type_complexity)]
pub(crate) fn harness_labels(
    path: &Path,
) -> anyhow::Result<(HashMap<String, String>, Vec<(String, i64, i64)>)> {
    let Some(store) = store::Store::existing(path)? else {
        return Ok(Default::default());
    };
    let sessions = store
        .harness_links()?
        .into_iter()
        .map(|(key, harness, _)| (key, harness))
        .collect();
    Ok((sessions, store.harness_launches()?))
}

pub(crate) fn session_key_for_recording(session: &Session) -> String {
    let id = session.native_id();
    format!(
        "{}:{}",
        session.client.id(),
        native_id(id).as_deref().unwrap_or(id)
    )
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct Event {
    #[serde(skip)]
    recording: Option<i64>,
    #[serde(skip)]
    log_evidence: bool,
    session: String,
    at: i64,
    end: i64,
    // Log timestamps are completion points unless the individual event reports a duration.
    elapsed: Option<i64>,
    kind: Kind,
    label: String,
    outcome: Option<Outcome>,
    call: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tool_span: Option<String>,
    origin: Origin,
}

impl Event {
    fn point(session: &str, at: i64, kind: Kind, label: String, origin: Origin) -> Self {
        Self {
            recording: None,
            log_evidence: false,
            session: session.to_owned(),
            at,
            end: at,
            elapsed: None,
            kind,
            label,
            outcome: None,
            call: None,
            tool_span: None,
            origin,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
enum Origin {
    Log,
    Span,
    Journal,
    ApprovalStream,
    Harness,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
enum Kind {
    Session,
    Prompt,
    Turn,
    Model,
    Transport,
    Tool,
    ToolIdentity,
    Command,
    Decision,
    Wait,
    Question,
    Compaction,
    Failure,
    Hook,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
enum Outcome {
    Ok,
    Failed,
    Allowed,
    Denied,
    Cancelled,
}

#[derive(Debug)]
struct Run {
    id: i64,
    client: Client,
    version: Option<String>,
    harness: Option<String>,
    kernel: Option<String>,
    started: i64,
    heartbeat: i64,
    elapsed: Option<i64>,
    exit_code: Option<i64>,
    capture: bool,
    logs: bool,
    spans: bool,
    rejected: i64,
    sessions: i64,
    events: i64,
    approval_stream: bool,
    pending_approvals: i64,
}

impl Run {
    fn live(&self) -> bool {
        self.elapsed.is_none() && now().saturating_sub(self.heartbeat) < OFFLINE_MS
    }

    fn received(&self) -> bool {
        self.logs || self.spans
    }
}

#[derive(Serialize)]
pub(crate) struct ReviewRecording {
    pub id: i64,
    pub client: Client,
    started_ms: i64,
    elapsed_ms: Option<i64>,
    harness: Option<String>,
    client_version: Option<String>,
    capture_enabled: bool,
    pub logs: bool,
    pub spans: bool,
    pub rejected: i64,
    pub events_in_period: usize,
    user_decisions_observed: Option<usize>,
    question_calls_observed: Option<usize>,
    permission_wait_ms_observed: Option<i64>,
    host_requests_observed: Option<usize>,
}

pub(crate) fn review_recordings(
    path: &Path,
    start: i64,
    end: i64,
) -> anyhow::Result<Option<Vec<ReviewRecording>>> {
    let Some(store) = store::Store::existing(path)? else {
        return Ok(None);
    };
    let snapshot = store.snapshot()?;
    let mut summaries = Vec::new();
    for run in store.recordings_started_in(start, end)? {
        let mut events = store.recording_events(run.id)?;
        events.retain(|event| (start..end).contains(&event.at));
        reconcile_events(&mut events);
        let count = |kind| events.iter().filter(|event| event.kind == kind).count();
        let waits = events.iter().filter(|event| {
            event.kind == Kind::Wait
                && event.origin == Origin::Span
                && event.end > event.at
                && event.end <= end
        });
        let elapsed_ms = run.elapsed.filter(|&ms| {
            ms >= 0
                && run
                    .started
                    .checked_add(ms)
                    .is_some_and(|finish| finish <= end)
        });
        let host_requests_observed = if run.approval_stream {
            Some(
                store
                    .recording_approvals(run.id)?
                    .iter()
                    .filter(|approval| (start..end).contains(&approval.start))
                    .count(),
            )
        } else {
            None
        };
        summaries.push(ReviewRecording {
            id: run.id,
            client: run.client,
            started_ms: run.started,
            elapsed_ms,
            harness: run.harness,
            client_version: run.version,
            capture_enabled: run.capture,
            logs: run.logs,
            spans: run.spans,
            rejected: run.rejected,
            events_in_period: events.len(),
            user_decisions_observed: events
                .iter()
                .any(|event| event.origin == Origin::Log || event.log_evidence)
                .then(|| count(Kind::Decision)),
            question_calls_observed: (!events.is_empty()).then(|| count(Kind::Question)),
            permission_wait_ms_observed: waits
                .clone()
                .next()
                .map(|_| union_ms(waits.map(|event| (event.at, event.end)))),
            host_requests_observed,
        });
    }
    snapshot.commit()?;
    Ok(Some(summaries))
}

fn now() -> i64 {
    Utc::now().timestamp_millis()
}

fn native_id(id: &str) -> Option<String> {
    let parsed = Uuid::parse_str(id).ok()?;
    (!parsed.is_nil()).then(|| parsed.hyphenated().to_string())
}

fn identifier(value: &str, max_len: usize) -> Option<&str> {
    (!value.is_empty()
        && value.len() <= max_len
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.' | b':')))
    .then_some(value)
}

// Adjacent intervals may overlap while an agent runs tools or subagents in parallel.
fn union_ms(events: impl Iterator<Item = (i64, i64)>) -> i64 {
    let mut bounds: Vec<_> = events.collect();
    bounds.sort_unstable();
    let mut total = 0i64;
    let mut right = i64::MIN;
    for (start, end) in bounds {
        total = total.saturating_add(end.saturating_sub(start.max(right)).max(0));
        right = right.max(end);
    }
    total
}

fn reconcile_events(events: &mut Vec<Event>) {
    let span_key = |event: &Event| {
        Some((
            event.recording?,
            event.session.clone(),
            event.tool_span.clone()?,
        ))
    };
    let tools: HashMap<_, _> = events
        .iter()
        .filter(|event| event.kind == Kind::ToolIdentity)
        .filter_map(|event| Some((span_key(event)?, (event.label.clone(), event.call.clone()))))
        .collect();
    events.retain(|event| event.kind != Kind::ToolIdentity);
    for event in events
        .iter_mut()
        .filter(|event| event.origin == Origin::Span)
    {
        if let Some((label, call)) = span_key(event).and_then(|key| tools.get(&key)) {
            if event.label == "Tool" {
                event.label.clone_from(label);
            }
            if event.call.is_none() {
                event.call.clone_from(call);
            }
            if event.kind == Kind::Tool && question_tool(&event.label) {
                event.kind = Kind::Question;
            }
        }
    }
    let key = |event: &Event| {
        let kind = if event.kind == Kind::Question {
            Kind::Tool
        } else {
            event.kind
        };
        Some((
            event.recording?,
            event.session.clone(),
            kind,
            event.call.clone()?,
        ))
    };
    let spans: HashMap<_, _> = events
        .iter()
        .enumerate()
        .filter(|(_, event)| event.origin == Origin::Span)
        .filter_map(|(index, event)| Some((key(event)?, index)))
        .collect();
    let mut remove = Vec::new();
    for index in 0..events.len() {
        if events[index].origin != Origin::Log {
            continue;
        }
        let Some(span) = key(&events[index]).and_then(|key| spans.get(&key).copied()) else {
            continue;
        };
        // Use the measured span interval while preserving explicit outcome
        // information that is sometimes present only in the matching log.
        let outcome = events[index].outcome;
        events[span].log_evidence = true;
        if events[span].outcome.is_none() || outcome == Some(Outcome::Failed) {
            events[span].outcome = outcome;
        }
        if events[span].label == "Tool" {
            events[span].label = events[index].label.clone();
        }
        if events[index].kind == Kind::Question {
            events[span].kind = Kind::Question;
        }
        remove.push(index);
    }
    let mut position = 0;
    let mut remove = remove.into_iter().peekable();
    events.retain(|_| {
        let keep = remove.peek() != Some(&position);
        if !keep {
            remove.next();
        }
        position += 1;
        keep
    });
}

fn question_tool(name: &str) -> bool {
    matches!(
        name,
        "AskUserQuestion" | "ask_user_question" | "request_user_input"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn concurrent_intervals_count_once() {
        assert_eq!(
            union_ms([(10, 30), (12, 20), (25, 40), (60, 70)].into_iter()),
            40
        );
    }

    #[test]
    fn a_span_keeps_the_matching_log_failure_and_leaves_other_launches_alone() {
        let event = |origin, recording, outcome| Event {
            recording: Some(recording),
            log_evidence: false,
            session: "session".into(),
            at: 10,
            end: 30,
            elapsed: Some(20),
            kind: Kind::Tool,
            label: "Read".into(),
            outcome,
            call: Some("call-id".into()),
            tool_span: None,
            origin,
        };
        let mut events = vec![
            event(Origin::Span, 1, None),
            event(Origin::Log, 1, Some(Outcome::Failed)),
            event(Origin::Log, 2, Some(Outcome::Ok)),
        ];
        reconcile_events(&mut events);
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].outcome, Some(Outcome::Failed));
        assert_eq!(events[0].origin, Origin::Span);
        assert!(events[0].log_evidence);
        assert_eq!(events[1].recording, Some(2));
    }

    #[test]
    fn trace_children_inherit_the_exact_tool_parent_identity() {
        let identity = Event {
            recording: Some(8),
            log_evidence: false,
            session: "session".into(),
            at: 10,
            end: 40,
            elapsed: None,
            kind: Kind::ToolIdentity,
            label: "AskUserQuestion".into(),
            outcome: None,
            call: Some("native-call".into()),
            tool_span: Some("parent-span".into()),
            origin: Origin::Span,
        };
        let mut child = identity.clone();
        child.kind = Kind::Tool;
        child.label = "Tool".into();
        child.call = None;
        child.elapsed = Some(20);
        let mut events = vec![child, identity];
        reconcile_events(&mut events);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].kind, Kind::Question);
        assert_eq!(events[0].label, "AskUserQuestion");
        assert_eq!(events[0].call.as_deref(), Some("native-call"));
        assert_eq!(events[0].elapsed, Some(20));
    }
}
