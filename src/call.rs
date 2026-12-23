//! What one call sent and returned, read from its log records when it is
//! opened. Nothing is kept: the text goes to the page and is dropped.

use std::fs::File;
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::path::Path;

use anyhow::{Context, Result};
use serde_json::{Value, json};

use crate::index::Session;
use crate::journal::{Client, providers};
use crate::mask::mask;
use crate::story::Call;

/// Longer texts are cut, and the page says so.
const TEXT_LIMIT: usize = 1 << 20;

/// The record at an offset. Logs only grow, so an old offset stays valid;
/// `None` means that the file no longer holds a record there.
fn record(path: &Path, offset: i64) -> Result<Option<Value>> {
    let mut file = BufReader::new(File::open(path).context("open journal")?);
    file.seek(SeekFrom::Start(u64::try_from(offset)?))?;
    let mut line = Vec::new();
    file.read_until(b'\n', &mut line)?;
    Ok(serde_json::from_slice(&line).ok())
}

fn inline(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => serde_json::to_string_pretty(other).unwrap_or_default(),
    }
}

/// Arguments as `name: value` lines, a lone text as itself.
fn arguments(value: &Value) -> String {
    let parsed = match value {
        Value::String(text) => serde_json::from_str::<Value>(text)
            .ok()
            .filter(Value::is_object),
        _ => None,
    };
    let value = parsed.as_ref().unwrap_or(value);
    let Some(fields) = value.as_object() else {
        return inline(value);
    };
    if let (1, Some(Value::String(only))) = (fields.len(), fields.values().next()) {
        return only.clone();
    }
    // The command comes first; the rest keeps the order of the log.
    let first = |name: &str| name != "command" && name != "cmd";
    let mut fields: Vec<_> = fields.iter().collect();
    fields.sort_by_key(|(name, _)| first(name));
    fields
        .into_iter()
        .map(|(name, value)| {
            let text = inline(value);
            if text.contains('\n') {
                format!("{name}:\n{text}")
            } else {
                format!("{name}: {text}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Readable text of a result. Pictures and other data are named, not shown.
fn text(value: &Value) -> String {
    match value {
        Value::Array(blocks) => blocks.iter().map(text).collect::<Vec<_>>().join("\n"),
        Value::Object(block) => {
            let kind = block.get("type").and_then(Value::as_str).unwrap_or("");
            if kind.contains("image") || block.contains_key("inlineData") {
                "[Picture. Lens does not show it.]".to_owned()
            } else if let Some(text) = block.get("text").and_then(Value::as_str) {
                text.to_owned()
            } else if let Some(content) = block.get("content") {
                text(content)
            } else if kind == "tool_reference" {
                format!("[Tool {}]", block["tool_name"].as_str().unwrap_or(""))
            } else {
                inline(value)
            }
        }
        Value::Null => String::new(),
        // Codex wraps some outputs in a JSON string.
        Value::String(raw) => match serde_json::from_str::<Value>(raw) {
            Ok(inner) if inner["output"].is_string() => {
                inner["output"].as_str().unwrap_or("").to_owned()
            }
            Ok(inner) if inner.is_array() && inner[0]["type"].is_string() => text(&inner),
            _ => raw.clone(),
        },
        other => other.to_string(),
    }
}

fn claude_block<'a>(record: &'a Value, field: &str, id: &str) -> Option<&'a Value> {
    record["message"]["content"]
        .as_array()?
        .iter()
        .find(|block| block[field] == id)
}

fn sent(client: Client, record: &Value, id: &str) -> Option<String> {
    match client {
        Client::Claude => claude_block(record, "id", id).map(|block| arguments(&block["input"])),
        Client::Codex => {
            let payload = &record["payload"];
            if payload["type"] == "item_completed" {
                let item = &payload["item"];
                return (item["id"] == id).then(|| match item["type"].as_str() {
                    Some("CommandExecution") => item["command"]
                        .as_array()
                        .and_then(|argv| argv.last())
                        .map_or_else(|| inline(&item["command"]), inline),
                    Some("FileChange") => changes(&item["changes"]),
                    Some("McpToolCall") => arguments(&item["arguments"]),
                    _ if !item["query"].is_null() => inline(&item["query"]),
                    _ => item["path"].as_str().unwrap_or_default().to_owned(),
                });
            }
            (payload["call_id"] == id || payload["id"] == id).then(|| {
                arguments(
                    payload
                        .get("arguments")
                        .or_else(|| payload.get("input"))
                        .unwrap_or(&Value::Null),
                )
            })
        }
        Client::Antigravity => {
            let ordinal: usize = id.rsplit_once(":call:")?.1.parse().ok()?;
            Some(arguments(&record["tool_calls"].get(ordinal)?["args"]))
        }
        _ => providers::tool_events(client, record)
            .into_iter()
            .find_map(|event| match event {
                providers::ToolEvent::Call {
                    id: found,
                    arguments: value,
                    ..
                } if found == id => Some(value.map_or_else(String::new, arguments)),
                _ => None,
            }),
    }
}

fn changes(value: &Value) -> String {
    let Some(files) = value.as_object() else {
        return inline(value);
    };
    files
        .iter()
        .map(|(path, change)| {
            let body = change["unified_diff"]
                .as_str()
                .or_else(|| change["content"].as_str())
                .map_or_else(|| inline(change), str::to_owned);
            format!("{path}\n{body}")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn returned(client: Client, record: &Value, id: &str) -> Option<String> {
    match client {
        Client::Claude => {
            claude_block(record, "tool_use_id", id).map(|block| text(&block["content"]))
        }
        Client::Codex => {
            let payload = &record["payload"];
            if payload["type"] == "item_completed" {
                let item = &payload["item"];
                return (item["id"] == id).then(|| match item["type"].as_str() {
                    Some("CommandExecution") => text(&item["aggregated_output"]),
                    Some("FileChange") => text(&item["stdout"]),
                    Some("McpToolCall") => {
                        text(item["result"].get("content").unwrap_or(&item["result"]))
                    }
                    _ => text(&item["results"]),
                });
            }
            (payload["call_id"] == id).then(|| text(&payload["output"]))
        }
        _ => providers::tool_events(client, record)
            .into_iter()
            .find_map(|event| match event {
                providers::ToolEvent::Result {
                    id: found,
                    output,
                    parts,
                    ..
                } if found == id => Some(
                    [output, parts]
                        .into_iter()
                        .flatten()
                        .map(text)
                        .collect::<Vec<_>>()
                        .join("\n"),
                ),
                _ => None,
            }),
    }
}

/// Masks before cutting, so that a key on the edge is not shown in part.
fn shown(text: &str) -> Value {
    let (mut masked, hidden) = mask(text);
    let bytes = masked.len();
    if bytes > TEXT_LIMIT {
        masked.truncate(masked.floor_char_boundary(TEXT_LIMIT));
    }
    json!({ "text": masked, "hidden": hidden, "bytes": bytes, "cut": bytes > TEXT_LIMIT })
}

/// `None` when the log no longer holds this call.
pub fn open(session: &Session, path: &Path, call: &Call) -> Result<Option<Value>> {
    let client = session.client;
    let Some(input) = record(path, call.offset)?.and_then(|record| sent(client, &record, &call.id))
    else {
        return Ok(None);
    };
    let output = match call.result {
        Some(offset) => record(path, offset)?
            .and_then(|record| returned(client, &record, &call.id))
            .map(|text| shown(&text)),
        None => None,
    };
    Ok(Some(json!({
        "key": call.key,
        "input": shown(&input),
        "output": output,
    })))
}
