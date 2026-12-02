use std::fs;
use std::path::{Path, PathBuf};

use chrono::DateTime;
use serde::Deserialize;
use serde_json::Value;

use super::{Client, Frame, IndexEvent, Usage, is_uuid};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct QwenUsage {
    prompt_token_count: Option<i64>,
    candidates_token_count: Option<i64>,
    cached_content_token_count: Option<i64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct KimiUsage {
    input_other: i64,
    input_cache_read: Option<i64>,
    input_cache_creation: Option<i64>,
    output: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Metering<'a> {
    model: Option<&'a str>,
    usage_metadata: Option<QwenUsage>,
    usage_scope: Option<&'a str>,
    usage: Option<KimiUsage>,
}

#[derive(Deserialize)]
struct KimiTime {
    time: Option<i64>,
    created_at: Option<i64>,
}

pub(super) fn indexing(
    client: Client,
    line: &[u8],
    offset: i64,
) -> serde_json::Result<(Option<i64>, IndexEvent<'_>)> {
    let frame = Frame::read(line)?;
    let at = if client == Client::Kimi {
        let kimi: KimiTime = serde_json::from_slice(line)?;
        kimi.time.or(kimi.created_at)
    } else {
        frame.time()
    };
    let mut event = IndexEvent {
        cwd: frame.cwd,
        ..IndexEvent::default()
    };
    match (client, frame.kind, frame.subtype) {
        (Client::Qwen, "assistant", _) => {
            let metering: Metering<'_> = serde_json::from_slice(line)?;
            event.model = metering.model;
            if let Some(usage) = metering.usage_metadata
                && let Some(input) = usage.prompt_token_count
                && let Some(output) = usage.candidates_token_count
            {
                // Qwen's candidates count already includes reasoning.
                event.request = sample(
                    frame.uuid,
                    offset,
                    input,
                    usage.cached_content_token_count,
                    output,
                );
            }
        }
        (Client::Qwen, "system", Some("chat_compression")) => {
            event.compaction = Some("chat_compression");
        }
        (Client::Kimi, "usage.record", _) => {
            let metering: Metering<'_> = serde_json::from_slice(line)?;
            // The final session record and step.end repeat provider counters.
            if metering.usage_scope == Some("turn")
                && let Some(usage) = metering.usage
            {
                let unread = usage
                    .input_other
                    .saturating_add(usage.input_cache_creation.unwrap_or(0));
                let input = unread.saturating_add(usage.input_cache_read.unwrap_or(0));
                event.model = metering.model;
                event.request = sample(None, offset, input, usage.input_cache_read, usage.output);
            }
        }
        (Client::Kimi, "context.apply_compaction", _) => {
            event.compaction = Some("context.apply_compaction");
        }
        _ => {}
    }
    Ok((at, event))
}

fn sample(
    id: Option<&str>,
    offset: i64,
    input: i64,
    cached: Option<i64>,
    output: i64,
) -> Option<(String, Usage)> {
    if input < 0 || output < 0 {
        return None;
    }
    let key = id.map_or_else(|| format!("offset:{offset}"), str::to_owned);
    let cached = cached.filter(|cached| (0..=input).contains(cached));
    Some((
        key,
        Usage {
            input,
            cached,
            output,
        },
    ))
}

pub(crate) fn is_kimi_id(value: &str) -> bool {
    value.strip_prefix("session_").is_some_and(|id| {
        !id.is_empty()
            && id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte))
    })
}

pub(crate) fn is_qwen_id(value: &str) -> bool {
    is_uuid(value)
}

pub(super) fn kimi_session_id(path: &Path) -> Option<&str> {
    let id = path.ancestors().nth(3)?.file_name()?.to_str()?;
    is_kimi_id(id).then_some(id)
}

#[derive(Deserialize)]
pub(crate) struct KimiMetadata {
    #[serde(alias = "workDir")]
    pub cwd: Option<String>,
    pub title: Option<String>,
}

pub(crate) fn kimi_metadata(path: &Path) -> Option<KimiMetadata> {
    let metadata = path.ancestors().nth(3)?.join("state.json");
    serde_json::from_slice(&fs::read(metadata).ok()?).ok()
}

pub(super) fn qwen_runtime_dir(config: &Path, home: &Path) -> Option<PathBuf> {
    let settings: Value =
        serde_json::from_slice(&fs::read(config.join("settings.json")).ok()?).ok()?;
    let path = settings["advanced"]["runtimeOutputDir"].as_str()?;
    if path.is_empty() {
        return None;
    }
    let path = Path::new(path);
    Some(
        path.strip_prefix("~")
            .map_or_else(|_| path.to_owned(), |relative| home.join(relative)),
    )
}

pub(crate) fn record_time(client: Client, value: &Value) -> Option<i64> {
    match client {
        Client::Kimi => value["time"]
            .as_i64()
            .or_else(|| value["created_at"].as_i64()),
        Client::Qwen => DateTime::parse_from_rfc3339(value["timestamp"].as_str()?)
            .ok()
            .map(|time| time.timestamp_millis()),
        Client::Antigravity => DateTime::parse_from_rfc3339(value["created_at"].as_str()?)
            .ok()
            .map(|time| time.timestamp_millis()),
        _ => None,
    }
}

pub(crate) fn qwen_parts(message: &Value) -> impl Iterator<Item = &Value> {
    message["parts"].as_array().into_iter().flatten()
}

pub(crate) fn kimi_contents(message: &Value) -> impl Iterator<Item = &Value> {
    message.as_array().into_iter().flatten()
}

pub(crate) fn qwen_user(record: &Value) -> bool {
    record["type"] == "user"
        && record["provenance"]
            .as_str()
            .is_none_or(|kind| kind == "real_user")
}

pub(crate) struct QwenNotification<'a> {
    pub text: &'a str,
    pub call_id: Option<&'a str>,
}

pub(crate) fn qwen_notifications(record: &Value) -> Option<Vec<QwenNotification<'_>>> {
    if record["type"] != "user"
        || record["provenance"] != "system"
        || record["subtype"] != "notification"
    {
        return None;
    }
    let [part] = record["message"]["parts"].as_array()?.as_slice() else {
        return None;
    };
    let mut remaining = part["text"].as_str()?;
    let mut notifications = Vec::new();
    while !remaining.trim().is_empty() {
        let body = remaining.trim_start().strip_prefix("<task-notification>")?;
        let (body, tail) = body.split_once("</task-notification>")?;
        let (_, header) = body
            .trim_start()
            .strip_prefix("<task-id>")?
            .split_once("</task-id>")?;
        // A call ID in the native header can identify the source. Text inside
        // the notification result may contain arbitrary tags.
        let call_id = header
            .trim_start()
            .strip_prefix("<tool-use-id>")
            .and_then(|id| id.split_once("</tool-use-id>"))
            .map(|(id, _)| id.trim())
            .filter(|id| !id.is_empty());
        let tail = tail.trim_start();
        notifications.push(QwenNotification {
            text: &remaining[..remaining.len() - tail.len()],
            call_id,
        });
        remaining = tail;
    }
    (!notifications.is_empty()).then_some(notifications)
}

pub(crate) fn prompt(client: Client, record: &Value) -> Option<String> {
    let (text, attachment) = match client {
        Client::Antigravity => (
            crate::titles::user_preview(super::antigravity::user_text(record)?),
            record["media"]
                .as_array()
                .is_some_and(|media| !media.is_empty()),
        ),
        Client::Qwen if qwen_user(record) => (
            qwen_parts(&record["message"]).find_map(|part| {
                (part["thought"] != true)
                    .then(|| part["text"].as_str())
                    .flatten()
                    .and_then(crate::titles::user_preview)
            }),
            qwen_parts(&record["message"]).any(|part| qwen_attachment(part).is_some()),
        ),
        Client::Kimi
            if matches!(record["type"].as_str(), Some("turn.prompt" | "turn.steer"))
                && record["origin"]["kind"]
                    .as_str()
                    .is_none_or(|kind| kind == "user") =>
        {
            (
                kimi_contents(&record["input"])
                    .find_map(|part| part["text"].as_str().and_then(crate::titles::user_preview)),
                kimi_contents(&record["input"]).any(|part| part["type"] != "text"),
            )
        }
        _ => return None,
    };
    text.or_else(|| attachment.then(|| "User attachment".to_owned()))
}

pub(crate) fn qwen_attachment(part: &Value) -> Option<&str> {
    part["inlineData"]["mimeType"]
        .as_str()
        .or_else(|| part["fileData"]["mimeType"].as_str())
}

pub(crate) enum ToolEvent<'a> {
    Call {
        id: &'a str,
        name: &'a str,
        arguments: Option<&'a Value>,
    },
    Result {
        id: &'a str,
        output: Option<&'a Value>,
        parts: Option<&'a Value>,
        failed: Option<bool>,
    },
}

pub(crate) fn tool_events(client: Client, record: &Value) -> Vec<ToolEvent<'_>> {
    match (client, record["type"].as_str()) {
        (Client::Qwen, Some("assistant")) => qwen_parts(&record["message"])
            .filter_map(|part| {
                let call = &part["functionCall"];
                Some(ToolEvent::Call {
                    id: call["id"].as_str()?,
                    name: call["name"].as_str()?,
                    arguments: call.get("args"),
                })
            })
            .collect(),
        (Client::Qwen, Some("tool_result")) => qwen_parts(&record["message"])
            .filter_map(|part| {
                let response = part.get("functionResponse")?;
                let details = &record["toolCallResult"];
                Some(ToolEvent::Result {
                    id: response["id"]
                        .as_str()
                        .or_else(|| details["callId"].as_str())?,
                    output: response["response"]
                        .get("output")
                        .or_else(|| response["response"].get("error")),
                    parts: response.get("parts"),
                    failed: details["status"].as_str().map(|status| status != "success"),
                })
            })
            .collect(),
        (Client::Kimi, Some("context.append_loop_event")) => {
            let event = &record["event"];
            let Some(id) = event["toolCallId"].as_str() else {
                return Vec::new();
            };
            let tool = match event["type"].as_str() {
                Some("tool.call") => event["name"].as_str().map(|name| ToolEvent::Call {
                    id,
                    name,
                    arguments: event.get("args"),
                }),
                Some("tool.result") => Some(ToolEvent::Result {
                    id,
                    output: event["result"].get("output"),
                    parts: None,
                    failed: event["result"]["isError"].as_bool(),
                }),
                _ => None,
            };
            tool.into_iter().collect()
        }
        _ => Vec::new(),
    }
}

pub(crate) fn read_record(line: &[u8], kinds: &[&[u8]]) -> Option<Value> {
    if !kinds
        .iter()
        .any(|kind| memchr::memmem::find(line, kind).is_some())
    {
        return None;
    }
    serde_json::from_slice(line).ok()
}
