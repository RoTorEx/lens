use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::time::Duration;

use memchr::memmem;
use rusqlite::{Connection, OpenFlags};
use serde::Deserialize;
use serde_json::Value;
use serde_json::value::RawValue;

use crate::index::Session;
use crate::journal::{self, Client, providers};

pub fn read(codex_home: &Path, sessions: &[Session]) -> HashMap<String, String> {
    let wanted: HashSet<_> = sessions
        .iter()
        .filter(|session| session.client == Client::Codex)
        .map(Session::native_id)
        .collect();
    let mut codex = codex_titles(codex_home, &wanted);
    sessions
        .iter()
        .filter_map(|session| {
            let name = match session.client {
                Client::Claude => claude_title(session),
                Client::Codex => codex
                    .remove(session.native_id())
                    .or_else(|| codex_first_message(session)),
                Client::Qwen | Client::Kimi | Client::Antigravity => native_title(session),
                Client::Gemini => None,
            };
            name.map(|name| (session.key.clone(), name))
        })
        .collect()
}

fn native_title(session: &Session) -> Option<String> {
    if session.client == Client::Kimi
        && let Some(title) = providers::kimi_metadata(&session.path)
            .and_then(|state| state.title)
            .as_deref()
            .and_then(clean)
    {
        return Some(title);
    }
    let markers: &[&[u8]] = if session.client == Client::Antigravity {
        &[b"\"USER_INPUT\""]
    } else if session.client == Client::Qwen {
        &[b"\"user\""]
    } else {
        &[b"\"turn.prompt\""]
    };
    let input = BufReader::new(File::open(&session.path).ok()?);
    input.split(b'\n').map_while(Result::ok).find_map(|line| {
        providers::prompt(session.client, &providers::read_record(&line, markers)?)
    })
}

#[derive(Deserialize)]
struct CodexEntry {
    id: String,
    thread_name: Option<String>,
}

fn codex_titles(home: &Path, wanted: &HashSet<&str>) -> HashMap<String, String> {
    let mut names = HashMap::new();
    if wanted.is_empty() {
        return names;
    }
    if let Ok(file) = File::open(home.join("session_index.jsonl")) {
        for bytes in BufReader::new(file).split(b'\n').map_while(Result::ok) {
            if let Ok(entry) = serde_json::from_slice::<CodexEntry>(&bytes)
                && wanted.contains(entry.id.as_str())
                && let Some(name) = entry.thread_name.as_deref().and_then(clean)
            {
                names.insert(entry.id, name);
            }
        }
    }
    if names.len() < wanted.len()
        && let Some(path) = codex_state(home)
        && let Ok(db) = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
    {
        let _ = db.busy_timeout(Duration::from_millis(80));
        if let Ok(mut query) = db
            .prepare("SELECT id, coalesce(nullif(trim(name), ''), title) FROM threads")
            .or_else(|_| db.prepare("SELECT id, title FROM threads"))
            && let Ok(rows) = query.query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
            })
        {
            for (id, title) in rows.flatten() {
                if wanted.contains(id.as_str())
                    && let Some(title) = title.as_deref().and_then(clean)
                {
                    names.entry(id).or_insert(title);
                }
            }
        }
    }
    names
}

fn codex_state(home: &Path) -> Option<PathBuf> {
    fs::read_dir(home)
        .ok()?
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name();
            let version = name
                .to_str()?
                .strip_prefix("state_")?
                .strip_suffix(".sqlite")?
                .parse::<u32>()
                .ok()?;
            entry
                .file_type()
                .ok()?
                .is_file()
                .then_some((version, entry.path()))
        })
        .max_by_key(|(version, _)| *version)
        .map(|(_, path)| path)
}

fn claude_title(session: &Session) -> Option<String> {
    let mut custom = None;
    let mut generated = None;
    let mut summary = None;
    let mut first_message = None;

    journal::scan(
        &session.path,
        session.stamp,
        0,
        session.offset,
        |_, line| {
            let candidate = [
                b"\"custom-title\"".as_slice(),
                b"\"ai-title\"",
                b"\"summary\"",
            ];
            if !candidate
                .iter()
                .any(|needle| memmem::find(line, needle).is_some())
                && (first_message.is_some() || memmem::find(line, b"\"user\"").is_none())
            {
                return Ok(());
            }
            let Ok(record) = serde_json::from_slice::<Value>(line) else {
                return Ok(());
            };
            if record.get("isSidechain").and_then(Value::as_bool) == Some(true) {
                return Ok(());
            }
            match record.get("type").and_then(Value::as_str) {
                Some("custom-title") => custom = field(&record, "customTitle").or(custom.take()),
                Some("ai-title") => generated = field(&record, "aiTitle").or(generated.take()),
                Some("summary") => summary = field(&record, "summary").or(summary.take()),
                Some("user") if first_message.is_none() => {
                    if record.get("isMeta").and_then(Value::as_bool) != Some(true)
                        && record.get("isCompactSummary").and_then(Value::as_bool) != Some(true)
                        && let Some(content) = record
                            .get("message")
                            .and_then(|message| message.get("content"))
                    {
                        first_message = user_text(content);
                    }
                }
                _ => {}
            }
            Ok(())
        },
    )
    .ok()?;

    custom.or(generated).or(summary).or(first_message)
}

fn codex_first_message(session: &Session) -> Option<String> {
    let file = File::open(&session.path).ok()?;
    for line in BufReader::new(file).split(b'\n').map_while(Result::ok) {
        if memmem::find(&line, b"\"user_message\"").is_none()
            && memmem::find(&line, b"\"user\"").is_none()
        {
            continue;
        }
        let Ok(frame) = journal::Frame::read(&line) else {
            continue;
        };
        let title = match frame.kind {
            "event_msg" => recorded_prompt(Client::Codex, &frame, &line),
            "response_item" => codex_transcript_prompt(&frame),
            _ => None,
        };
        if let Some(title) = title {
            return Some(title);
        }
    }
    None
}

pub fn recorded_prompt(client: Client, frame: &journal::Frame<'_>, line: &[u8]) -> Option<String> {
    match (client, frame.kind) {
        (Client::Codex, "event_msg") => {
            let payload = serde_json::from_str::<Value>(frame.payload?.get()).ok()?;
            (payload["type"].as_str() == Some("user_message"))
                .then(|| field(&payload, "message").unwrap_or_else(|| "User prompt".to_owned()))
        }
        (Client::Claude, "user") => {
            let user: ClaudeUser<'_> = serde_json::from_slice(line).ok()?;
            user.preview()
        }
        _ => None,
    }
}

pub fn codex_user_blocks(payload: &Value) -> Option<impl Iterator<Item = &Value>> {
    if payload["role"] != "user" {
        return None;
    }
    Some(
        journal::codex_message_blocks(payload)?.filter_map(|(block, source)| {
            let user = source.map_or_else(
                || {
                    !block["text"].as_str().is_some_and(|text| {
                        let text = text.trim_start();
                        text.starts_with("<environment_context>")
                            || text.starts_with("<INSTRUCTIONS>")
                            || (text.starts_with("# AGENTS.md instructions")
                                && text.contains("<INSTRUCTIONS>"))
                    })
                },
                |source| source == "user",
            );
            user.then_some(block)
        }),
    )
}

pub fn codex_transcript_prompt(frame: &journal::Frame<'_>) -> Option<String> {
    let payload = serde_json::from_str::<Value>(frame.payload?.get()).ok()?;
    let mut blocks = codex_user_blocks(&payload)?;
    let first = blocks.next()?;
    let mut attached = false;
    for block in std::iter::once(first).chain(blocks) {
        if let Some(text) = block["text"].as_str().and_then(user_preview) {
            return Some(text);
        }
        attached |= matches!(block["type"].as_str(), Some("input_image" | "input_file"));
    }
    attached.then(|| "User attachment".to_owned())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClaudeUser<'a> {
    is_meta: Option<bool>,
    is_compact_summary: Option<bool>,
    is_visible_in_transcript_only: Option<bool>,
    #[serde(borrow)]
    message: UserMessage<'a>,
}

#[derive(Deserialize)]
struct UserMessage<'a> {
    #[serde(borrow)]
    content: &'a RawValue,
}

#[derive(Deserialize)]
struct UserBlock<'a> {
    #[serde(rename = "type")]
    kind: &'a str,
    #[serde(borrow)]
    text: Option<std::borrow::Cow<'a, str>>,
}

impl ClaudeUser<'_> {
    fn preview(&self) -> Option<String> {
        if [
            self.is_meta,
            self.is_compact_summary,
            self.is_visible_in_transcript_only,
        ]
        .contains(&Some(true))
        {
            return None;
        }
        let preview = |text: &str| {
            (!text.trim_start().starts_with("<command-name>"))
                .then(|| user_preview(text))
                .flatten()
        };
        let content = self.message.content.get();
        if !content.starts_with('[') {
            return preview(&serde_json::from_str::<String>(content).ok()?);
        }
        let blocks: Vec<UserBlock<'_>> = serde_json::from_str(content).ok()?;
        if blocks.iter().any(|block| block.kind == "tool_result") {
            return None;
        }
        blocks
            .iter()
            .filter(|block| block.kind == "text")
            .find_map(|block| block.text.as_deref().and_then(preview))
            .or_else(|| {
                blocks
                    .iter()
                    .any(|block| matches!(block.kind, "image" | "document"))
                    .then(|| "User attachment".to_owned())
            })
    }
}

fn user_text(value: &Value) -> Option<String> {
    if let Some(text) = value.as_str() {
        return user_preview(text);
    }
    value.as_array()?.iter().find_map(|block| {
        (block.get("type").and_then(Value::as_str) == Some("text"))
            .then(|| {
                block
                    .get("text")
                    .and_then(Value::as_str)
                    .and_then(user_preview)
            })
            .flatten()
    })
}

pub(crate) fn user_preview(text: &str) -> Option<String> {
    let text = text.trim_start();
    if text.starts_with("<system-reminder>") || text.starts_with("<local-command-") {
        None
    } else {
        clean(text)
    }
}

fn field(record: &Value, name: &str) -> Option<String> {
    record.get(name).and_then(Value::as_str).and_then(clean)
}

fn clean(value: &str) -> Option<String> {
    let prefix = &value[..value.floor_char_boundary(value.len().min(1_024))];
    let words = prefix.split_whitespace().collect::<Vec<_>>().join(" ");
    (!words.is_empty()).then(|| crate::label(&words, 160))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn preview(client: Client, record: Value) -> Option<String> {
        let line = serde_json::to_vec(&record).unwrap();
        recorded_prompt(client, &journal::Frame::read(&line).unwrap(), &line)
    }

    #[test]
    fn codex_transcript_prompt_uses_user_text_and_skips_startup_blocks() {
        let transcript = |blocks: &[&str]| {
            let line = serde_json::to_vec(&json!({
                "type": "response_item",
                "payload": {
                    "type": "message", "role": "user",
                    "content": blocks.iter().map(|text| json!({"type":"input_text", "text":text})).collect::<Vec<_>>(),
                },
            })).unwrap();
            codex_transcript_prompt(&journal::Frame::read(&line).unwrap())
        };
        assert_eq!(
            transcript(&[
                "# AGENTS.md instructions\n<INSTRUCTIONS>setup</INSTRUCTIONS>",
                "<environment_context>cwd</environment_context>"
            ]),
            None
        );
        assert_eq!(
            transcript(&["Inspect the failing worker"]).as_deref(),
            Some("Inspect the failing worker")
        );
        let line = serde_json::to_vec(&json!({
            "type":"response_item",
            "payload":{
                "type":"message","role":"user",
                "content":[
                    {"type":"input_text","text":"Do not use this workspace instruction as a title"},
                    {"type":"input_text","text":"Inspect the failing worker"}
                ],
                "internal_chat_message_metadata_passthrough":{"content_item_metadata":[
                    {"provenance":{"type":"agents_md"}},
                    {"provenance":{"type":"user"}}
                ]}
            }
        }))
        .unwrap();
        assert_eq!(
            codex_transcript_prompt(&journal::Frame::read(&line).unwrap()).as_deref(),
            Some("Inspect the failing worker")
        );
    }

    #[test]
    fn prompt_previews_follow_client_records_instead_of_replayed_messages() {
        assert_eq!(
            preview(Client::Codex, json!({"type":"event_msg","payload":{"type":"user_message","message":"Look\n again"}})).as_deref(),
            Some("Look again")
        );
        assert_eq!(
            preview(
                Client::Codex,
                json!({"type":"response_item","payload":{"type":"message","role":"user","content":"Look again"}})
            ),
            None
        );
        let message = json!({"content":[{"type":"text","text":"<system-reminder>extra"},{"type":"text","text":"Inspect the runner"}]});
        assert_eq!(
            preview(Client::Claude, json!({"type":"user","message":message})).as_deref(),
            Some("Inspect the runner")
        );
        for flag in ["isMeta", "isCompactSummary", "isVisibleInTranscriptOnly"] {
            let mut record = json!({"type":"user","message":message});
            record[flag] = json!(true);
            assert_eq!(preview(Client::Claude, record), None);
        }
        assert_eq!(
            preview(
                Client::Claude,
                json!({"type":"user","message":{"content":[{"type":"tool_result","content":"result"},{"type":"text","text":"generated text"}]}})
            ),
            None
        );
        assert_eq!(
            preview(Client::Claude, json!({"type":"user","message":{"content":[{"type":"image","source":{"data":"fixture"}}]}})).as_deref(),
            Some("User attachment")
        );
    }
}
