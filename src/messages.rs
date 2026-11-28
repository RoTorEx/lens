//! Per-message token estimates for the dashboard's context view.
//!
//! One pass over a journal estimates the visible text of user messages,
//! assistant text, tool call arguments and thinking, and assigns each to the
//! first request whose input can contain it. Tool results come from
//! `detail::collect`, which links them by call ID. Text is tokenized in memory
//! and dropped; only labels, sizes and request numbers leave this module.

use anyhow::Result;
use serde_json::Value;
use tiktoken_rs::o200k_base_singleton;

use crate::detail::{Attribution, estimate_text};
use crate::index::{Request, Session};
use crate::journal::{self, Client, Frame};
use crate::titles;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Prompt,
    Assistant,
    Call,
    Thinking,
    Result,
    Attachment,
    Summary,
}

impl Kind {
    pub fn id(self) -> &'static str {
        match self {
            Self::Prompt => "prompt",
            Self::Assistant => "assistant",
            Self::Call => "call",
            Self::Thinking => "thinking",
            Self::Result => "result",
            Self::Attachment => "attachment",
            Self::Summary => "summary",
        }
    }
}

#[derive(Debug)]
pub struct Message {
    /// One-based number of the first request that can contain the message.
    pub request: usize,
    pub kind: Kind,
    pub tool: Option<String>,
    pub label: String,
    /// `None` when the journal does not expose the text, for example
    /// redacted thinking or an image.
    pub tokens: Option<i64>,
}

pub struct Context {
    pub messages: Vec<Message>,
    /// The model context window recorded with each request (Codex only).
    pub windows: Vec<Option<i64>>,
}

pub fn collect(
    session: &Session,
    requests: &[Request],
    attribution: Option<&Attribution>,
) -> Result<Context> {
    let bpe = o200k_base_singleton();
    let estimate = |text: &str| estimate_text(text, bpe);
    // A message recorded at offset `o` first reaches the next request whose
    // usage is recorded after it.
    let next = |offset: i64| requests.partition_point(|request| request.offset <= offset) + 1;
    let mut messages = Vec::new();
    let mut window_marks: Vec<(i64, i64)> = Vec::new();
    let mut push =
        |request: usize, kind: Kind, tool: Option<String>, label: String, tokens: Option<i64>| {
            // The first request's input is the startup context plus the first
            // prompt; it is reported as a whole, not as messages.
            if request > 1 && request <= requests.len() {
                messages.push(Message {
                    request,
                    kind,
                    tool,
                    label,
                    tokens,
                });
            }
        };
    journal::scan(
        &session.path,
        session.stamp,
        0,
        session.offset,
        |offset, line| {
            let Ok(frame) = Frame::read(line) else {
                return Ok(());
            };
            if frame.sidechain {
                return Ok(());
            }
            let n = next(offset);
            match (session.client, frame.kind) {
                (Client::Claude, "user") => {
                    let Ok(value) = serde_json::from_slice::<Value>(line) else {
                        return Ok(());
                    };
                    let text = user_text(&value["message"]["content"]);
                    if text.is_empty() {
                        return Ok(());
                    }
                    let tokens = Some(estimate(&text));
                    if value["isCompactSummary"].as_bool() == Some(true) {
                        push(n, Kind::Summary, None, "Compaction summary".into(), tokens);
                    } else if let Some(preview) =
                        titles::recorded_prompt(session.client, &frame, line)
                    {
                        push(n, Kind::Prompt, None, preview, tokens);
                    } else {
                        push(n, Kind::Prompt, None, "Other user-role text".into(), tokens);
                    }
                }
                (Client::Claude, "assistant") => {
                    let Some(message) = frame.message else {
                        return Ok(());
                    };
                    let Ok(value) = serde_json::from_str::<Value>(message.get()) else {
                        return Ok(());
                    };
                    for block in value["content"].as_array().into_iter().flatten() {
                        match block["type"].as_str() {
                            Some("text") => {
                                let text = block["text"].as_str().unwrap_or_default();
                                push(
                                    n,
                                    Kind::Assistant,
                                    None,
                                    "Assistant text".into(),
                                    Some(estimate(text)),
                                );
                            }
                            Some("thinking") => {
                                let text = block["thinking"].as_str().unwrap_or_default();
                                let tokens = (!text.is_empty()).then(|| estimate(text));
                                push(n, Kind::Thinking, None, "Thinking".into(), tokens);
                            }
                            Some("redacted_thinking") => {
                                push(n, Kind::Thinking, None, "Thinking".into(), None);
                            }
                            Some("tool_use") => {
                                let name = block["name"].as_str().unwrap_or("tool").to_owned();
                                let input = block["input"].to_string();
                                push(
                                    n,
                                    Kind::Call,
                                    Some(name.clone()),
                                    name,
                                    Some(estimate(&input)),
                                );
                            }
                            _ => {}
                        }
                    }
                }
                (Client::Codex, "response_item") => {
                    let Some(payload) = frame.payload else {
                        return Ok(());
                    };
                    let Ok(value) = serde_json::from_str::<Value>(payload.get()) else {
                        return Ok(());
                    };
                    match value["type"].as_str() {
                        Some("message") => {
                            let text = codex_text(&value["content"]);
                            if text.is_empty() {
                                return Ok(());
                            }
                            let tokens = Some(estimate(&text));
                            match value["role"].as_str() {
                                Some("assistant") => {
                                    push(n, Kind::Assistant, None, "Assistant text".into(), tokens)
                                }
                                Some("user") => {
                                    let label = titles::codex_transcript_prompt(&frame)
                                        .unwrap_or_else(|| "Other user-role text".into());
                                    push(n, Kind::Prompt, None, label, tokens);
                                }
                                _ => push(
                                    n,
                                    Kind::Prompt,
                                    None,
                                    "Developer or system text".into(),
                                    tokens,
                                ),
                            }
                        }
                        Some("reasoning") => {
                            push(n, Kind::Thinking, None, "Reasoning".into(), None)
                        }
                        Some("function_call" | "custom_tool_call") => {
                            let name = value["name"].as_str().unwrap_or("tool").to_owned();
                            let input = value["arguments"]
                                .as_str()
                                .or(value["input"].as_str())
                                .unwrap_or_default();
                            push(
                                n,
                                Kind::Call,
                                Some(name.clone()),
                                name,
                                Some(estimate(input)),
                            );
                        }
                        _ => {}
                    }
                }
                (Client::Codex, "event_msg") => {
                    let Some(payload) = frame.payload else {
                        return Ok(());
                    };
                    if memchr::memmem::find(payload.get().as_bytes(), b"model_context_window")
                        .is_some()
                        && let Ok(value) = serde_json::from_str::<Value>(payload.get())
                    {
                        let window = value["info"]["model_context_window"]
                            .as_i64()
                            .or(value["model_context_window"].as_i64());
                        if let Some(window) = window.filter(|window| *window > 0) {
                            window_marks.push((offset, window));
                        }
                    }
                }
                _ => {}
            }
            Ok(())
        },
    )?;

    if let Some(attribution) = attribution {
        for (i, outputs) in attribution.by_request.iter().enumerate() {
            for output in outputs {
                let kind = if output.has_attachments() {
                    Kind::Attachment
                } else {
                    Kind::Result
                };
                push(
                    i + 1,
                    kind,
                    Some(output.tool.name().to_owned()),
                    output.description(),
                    output.estimate,
                );
            }
        }
    }
    messages.sort_by_key(|message| message.request);
    let windows = requests
        .iter()
        .map(|request| {
            let at = window_marks.partition_point(|(offset, _)| *offset <= request.offset);
            at.checked_sub(1).map(|i| window_marks[i].1)
        })
        .collect();
    Ok(Context { messages, windows })
}

fn user_text(content: &Value) -> String {
    match content {
        Value::String(text) => text.clone(),
        Value::Array(blocks) => blocks
            .iter()
            .filter(|block| block["type"].as_str() == Some("text"))
            .filter_map(|block| block["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

fn codex_text(content: &Value) -> String {
    content
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|block| block["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n")
}
