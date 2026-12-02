use std::collections::HashMap;

use anyhow::{Context, Result};
use chrono::DateTime;
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::{Event, Kind, Origin, Outcome, identifier, native_id, question_tool};
use crate::journal::Client;

#[derive(Clone, Copy)]
pub(super) enum Signal {
    Logs,
    Traces,
}

impl Signal {
    pub(super) fn path(self) -> &'static str {
        match self {
            Self::Logs => "logs",
            Self::Traces => "traces",
        }
    }
}

pub(super) struct Batch {
    pub events: Vec<(String, Event)>,
}

type Attributes<'a> = HashMap<&'a str, &'a Value>;

pub(super) fn decode(bytes: &[u8], client: Client, signal: Signal) -> Result<Batch> {
    let value: Value = serde_json::from_slice(bytes).context("invalid OTLP JSON")?;
    let (groups, scopes, records) = match signal {
        Signal::Logs => ("resourceLogs", "scopeLogs", "logRecords"),
        Signal::Traces => ("resourceSpans", "scopeSpans", "spans"),
    };
    let groups = value[groups].as_array().context("missing OTLP data")?;
    let mut events = Vec::new();
    for group in groups {
        let Some(scopes) = group[scopes].as_array() else {
            continue;
        };
        for scope in scopes {
            let Some(records) = scope[records].as_array() else {
                continue;
            };
            for record in records {
                if let Some(event) = event(client, signal, record) {
                    events.push(event);
                }
            }
        }
    }
    Ok(Batch { events })
}

fn event(client: Client, signal: Signal, record: &Value) -> Option<(String, Event)> {
    let attrs: Attributes<'_> = record["attributes"]
        .as_array()?
        .iter()
        .filter_map(|entry| Some((entry["key"].as_str()?, &entry["value"])))
        .collect();
    let session = native_id(string(
        &attrs,
        match client {
            Client::Claude => "session.id",
            Client::Codex => "conversation.id",
            Client::Qwen | Client::Kimi | Client::Antigravity | Client::Gemini => return None,
        },
    )?)?;
    let model = string(&attrs, "model").and_then(|value| identifier(value, 64));
    let tool_name = string(&attrs, "tool_name_safe")
        .or_else(|| string(&attrs, "tool_name"))
        .and_then(|value| identifier(value, 80));
    let name = tool_name.unwrap_or("Tool");
    let tool = match (client, string(&attrs, "tool_namespace"), tool_name) {
        (Client::Codex, Some(namespace), Some(name)) => identifier(namespace, 64).map_or_else(
            || name.to_owned(),
            |namespace| format!("{namespace}.{name}"),
        ),
        _ => name.to_owned(),
    };
    let question = question_tool(name);
    let call_id = string(&attrs, "call_id")
        .or_else(|| string(&attrs, "tool_use_id"))
        .or_else(|| string(&attrs, "gen_ai.tool.call.id"));
    let request_id = string(&attrs, "request_id").or_else(|| string(&attrs, "gen_ai.response.id"));
    let status = attr(&attrs, "success")
        .and_then(|value| value.as_bool().or_else(|| value.as_str()?.parse().ok()))
        .map(|success| {
            if success {
                Outcome::Ok
            } else {
                Outcome::Failed
            }
        });
    let elapsed = attr(&attrs, "duration_ms").and_then(nonnegative);
    let raw_name = match signal {
        Signal::Logs => string(&attrs, "event.name")
            .or_else(|| record["eventName"].as_str())
            .or_else(|| record["body"]["stringValue"].as_str())?,
        Signal::Traces => record["name"].as_str()?,
    };

    let (origin, at, end, occurred) = match signal {
        Signal::Logs => {
            let time = nonnegative(&record["timeUnixNano"]).filter(|value| *value > 0);
            let end = time.map(|value| value / 1_000_000).or_else(|| {
                let time = DateTime::parse_from_rfc3339(string(&attrs, "event.timestamp")?).ok()?;
                Some(time.timestamp_millis())
            })?;
            (Origin::Log, end, end, time.unwrap_or(end))
        }
        Signal::Traces => {
            let start = nonnegative(&record["startTimeUnixNano"]).filter(|value| *value > 0)?;
            let end = nonnegative(&record["endTimeUnixNano"]).filter(|value| *value >= start)?;
            (Origin::Span, start / 1_000_000, end / 1_000_000, start)
        }
    };
    let elapsed = if origin == Origin::Span {
        Some(end - at)
    } else {
        elapsed
    };
    let kind;
    let label;
    let mut outcome = status;
    match (client, signal, raw_name) {
        (Client::Codex, Signal::Logs, "codex.conversation_starts")
        | (Client::Claude, Signal::Logs, "session_start" | "claude_code.session.start") => {
            kind = Kind::Session;
            label = model.unwrap_or("Session started").to_owned();
        }
        (Client::Codex, Signal::Logs, "codex.user_prompt") => {
            kind = Kind::Prompt;
            label = "Prompt submitted".to_owned();
        }
        (Client::Claude, Signal::Traces, "claude_code.interaction") => {
            kind = Kind::Turn;
            label = "Prompt turn".to_owned();
        }
        (Client::Claude, Signal::Traces, "claude_code.llm_request")
        | (Client::Claude, Signal::Logs, "api_request" | "claude_code.api_request") => {
            kind = Kind::Model;
            label = model.unwrap_or("Model request").to_owned();
        }
        (Client::Claude, Signal::Logs, "api_error" | "claude_code.api_error") => {
            kind = Kind::Failure;
            label = http_label(&attrs, "Model error");
            outcome = Some(Outcome::Failed);
        }
        (Client::Codex, Signal::Logs, "codex.api_request" | "codex.websocket_request") => {
            kind = Kind::Transport;
            label = http_label(
                &attrs,
                if raw_name == "codex.api_request" {
                    "API request"
                } else {
                    "WebSocket request"
                },
            );
        }
        (Client::Codex, Signal::Logs, "codex.sse_event" | "codex.websocket_event")
            if status == Some(Outcome::Failed) =>
        {
            kind = Kind::Failure;
            label = "Stream error".to_owned();
        }
        (Client::Codex, Signal::Logs, "codex.tool_result")
        | (Client::Claude, Signal::Logs, "tool_result" | "claude_code.tool_result")
        | (Client::Claude, Signal::Traces, "claude_code.tool.execution") => {
            kind = if question { Kind::Question } else { Kind::Tool };
            label = tool;
        }
        (Client::Codex, Signal::Logs, "codex.tool_decision")
            if string(&attrs, "source")
                .is_some_and(|source| source.eq_ignore_ascii_case("user")) =>
        {
            kind = Kind::Decision;
            label = tool;
            outcome = decision(&attrs);
        }
        (Client::Claude, Signal::Logs, "tool_decision" | "claude_code.tool_decision")
            if matches!(
                string(&attrs, "source"),
                Some("user_temporary" | "user_permanent" | "user_reject" | "user_abort")
            ) =>
        {
            kind = Kind::Decision;
            label = tool;
            outcome = if string(&attrs, "source") == Some("user_abort") {
                Some(Outcome::Cancelled)
            } else {
                decision(&attrs)
            };
        }
        (Client::Claude, Signal::Traces, "claude_code.tool") => {
            kind = Kind::ToolIdentity;
            label = tool;
        }
        (Client::Claude, Signal::Traces, "claude_code.tool.blocked_on_user")
            if matches!(
                string(&attrs, "source"),
                Some("user_temporary" | "user_permanent" | "user_reject")
            ) =>
        {
            kind = Kind::Wait;
            label = tool;
            outcome = decision(&attrs);
        }
        _ => return None,
    }
    if outcome.is_none() && matches!(record["status"]["code"].as_i64(), Some(2)) {
        outcome = Some(Outcome::Failed);
    }
    let call = match kind {
        Kind::Model => request_id,
        _ => call_id,
    }
    .and_then(|id| identifier(id, 120))
    .map(str::to_owned);
    let elapsed = match kind {
        Kind::Turn | Kind::Model | Kind::Transport | Kind::Tool | Kind::Question | Kind::Wait => {
            elapsed
        }
        _ => None,
    };
    let tool_span = match (origin, kind) {
        (Origin::Span, Kind::ToolIdentity) => record["spanId"].as_str(),
        (Origin::Span, Kind::Tool | Kind::Question | Kind::Wait) => record["parentSpanId"].as_str(),
        _ => None,
    }
    .and_then(|id| identifier(id, 40))
    .map(str::to_owned);
    let event = Event {
        recording: None,
        log_evidence: false,
        session,
        at,
        end,
        elapsed,
        kind,
        label,
        outcome,
        call,
        tool_span,
        origin,
    };
    // Native IDs/sequences are used only for deduplication. The persisted
    // digest excludes the payload, raw metadata and credentials.
    let mut fingerprint = Sha256::new();
    fingerprint.update(serde_json::to_vec(&event).ok()?);
    fingerprint.update(occurred.to_le_bytes());
    if let Some(sequence) = attr(&attrs, "event.sequence")
        .or_else(|| attr(&attrs, "tool_result_seq"))
        .and_then(nonnegative)
    {
        fingerprint.update(sequence.to_le_bytes());
    }
    if let Some(span) = record["spanId"].as_str().and_then(|id| identifier(id, 40)) {
        fingerprint.update(span.as_bytes());
    }
    Some((format!("{:x}", fingerprint.finalize()), event))
}

fn attr<'a>(attrs: &Attributes<'a>, key: &str) -> Option<&'a Value> {
    let value = attrs.get(key)?;
    ["stringValue", "boolValue", "intValue", "doubleValue"]
        .iter()
        .find_map(|field| value.get(field))
}

fn string<'a>(attrs: &Attributes<'a>, key: &str) -> Option<&'a str> {
    attr(attrs, key)?.as_str()
}

fn nonnegative(value: &Value) -> Option<i64> {
    value
        .as_i64()
        .or_else(|| value.as_str()?.parse().ok())
        .filter(|value| *value >= 0)
}

fn decision(attrs: &Attributes<'_>) -> Option<Outcome> {
    match string(attrs, "decision")? {
        "accept"
        | "approved"
        | "approved_for_session"
        | "approved_with_amendment"
        | "approved_mcp_policy_amendment"
        | "approved_with_network_policy_allow" => Some(Outcome::Allowed),
        "reject" | "denied" | "denied_with_network_policy_deny" => Some(Outcome::Denied),
        "cancelled" | "abort" => Some(Outcome::Cancelled),
        _ => None,
    }
}

fn http_label(attrs: &Attributes<'_>, label: &str) -> String {
    let status = attr(attrs, "http.response.status_code")
        .or_else(|| attr(attrs, "status_code"))
        .and_then(nonnegative)
        .filter(|status| (100..=599).contains(status));
    status.map_or_else(
        || label.to_owned(),
        |status| format!("{label} · HTTP {status}"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const ID: &str = "8447e7ae-7ac8-4407-b131-849ec2f883d3";

    fn attributes(fields: &[(&str, Value)]) -> Vec<Value> {
        fields
            .iter()
            .map(|(key, value)| json!({"key":key, "value":value}))
            .collect()
    }

    fn codex_event(name: &str, extra: &[(&str, Value)]) -> Value {
        let mut fields = vec![
            ("conversation.id", json!({"stringValue": ID})),
            ("event.name", json!({"stringValue": name})),
        ];
        fields.extend_from_slice(extra);
        json!({"timeUnixNano": "1770000001234567890", "attributes": attributes(&fields)})
    }

    #[test]
    fn strips_raw_content_preserves_native_decisions_and_latency() {
        let decision = |source: &str| {
            codex_event(
                "codex.tool_decision",
                &[
                    ("source", json!({"stringValue": source})),
                    ("decision", json!({"stringValue": "approved"})),
                ],
            )
        };
        assert!(event(Client::Codex, Signal::Logs, &decision("Config")).is_none());
        let (_, decision) = event(Client::Codex, Signal::Logs, &decision("User")).unwrap();
        assert_eq!(decision.kind, Kind::Decision);
        assert_eq!(decision.outcome, Some(Outcome::Allowed));
        assert_eq!(decision.elapsed, None);

        let record = codex_event(
            "codex.tool_result",
            &[
                ("tool_name", json!({"stringValue": "exec_command"})),
                ("arguments", json!({"stringValue": "ARGUMENT_CANARY"})),
                ("output", json!({"stringValue": "OUTPUT_CANARY"})),
                ("user.email", json!({"stringValue": "IDENTITY_CANARY"})),
                ("duration_ms", json!({"stringValue": "123"})),
                ("success", json!({"stringValue": "false"})),
            ],
        );
        let (key, result) = event(Client::Codex, Signal::Logs, &record).unwrap();
        assert_eq!(result.kind, Kind::Tool);
        assert_eq!(result.end, result.at);
        assert_eq!(result.elapsed, Some(123));
        assert_eq!(result.outcome, Some(Outcome::Failed));
        assert!(!serde_json::to_string(&result).unwrap().contains("CANARY"));
        assert_eq!(event(Client::Codex, Signal::Logs, &record).unwrap().0, key);
        let batch = json!({"resourceLogs":[{"scopeLogs":[{"logRecords":[record]}]}]});
        assert_eq!(
            decode(batch.to_string().as_bytes(), Client::Codex, Signal::Logs)
                .unwrap()
                .events[0]
                .0,
            key
        );
    }

    #[test]
    fn claude_wait_excludes_automatic_decisions() {
        let span = |source: &str| {
            json!({
                "name":"claude_code.tool.blocked_on_user",
                "startTimeUnixNano":"1770000001000000000",
                "endTimeUnixNano":"1770000003000000000",
                "attributes":attributes(&[
                    ("session.id",json!({"stringValue":ID})),
                    ("decision",json!({"stringValue":"accept"})),
                    ("source",json!({"stringValue":source}))
                ])
            })
        };
        assert!(event(Client::Claude, Signal::Traces, &span("config")).is_none());
        let (_, wait) = event(Client::Claude, Signal::Traces, &span("user_temporary")).unwrap();
        assert_eq!(wait.kind, Kind::Wait);
        assert_eq!(wait.elapsed, Some(2000));
    }

    #[test]
    fn a_claude_user_denial_appears_in_both_supported_signals() {
        let attrs = attributes(&[
            ("session.id", json!({"stringValue": ID})),
            ("tool_use_id", json!({"stringValue":"toolu_123"})),
            ("source", json!({"stringValue":"user_reject"})),
            ("decision", json!({"stringValue":"reject"})),
            ("event.name", json!({"stringValue":"tool_decision"})),
        ]);
        let log = json!({"timeUnixNano":"1770000003000000000", "attributes":attrs});
        let trace = json!({
            "name":"claude_code.tool.blocked_on_user",
            "startTimeUnixNano":"1770000001000000000",
            "endTimeUnixNano":"1770000003000000000",
            "attributes":attrs
        });
        let (_, log) = event(Client::Claude, Signal::Logs, &log).unwrap();
        let (_, trace) = event(Client::Claude, Signal::Traces, &trace).unwrap();
        assert_eq!(log.kind, Kind::Decision);
        assert_eq!(trace.kind, Kind::Wait);
        assert_eq!(log.outcome, Some(Outcome::Denied));
        assert_eq!(trace.outcome, Some(Outcome::Denied));
        assert_eq!(trace.elapsed, Some(2_000));
    }
}
