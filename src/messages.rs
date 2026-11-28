//! Per-request context composition for the dashboard.
//!
//! Claude journals record each request's exact message list; `snapshot`
//! reconstructs it. Other journals fall back to journal order here: a message
//! reaches the next request whose usage is recorded after it, and a request's
//! context is every message since its compaction segment began. Text is
//! tokenized in memory with o200k and dropped; only labels, sizes and request
//! numbers leave these modules.

use anyhow::Result;
use serde_json::{Value, json};
use tiktoken_rs::o200k_base_singleton;

use crate::detail::{Attribution, estimate_text};
use crate::index::{Request, Session};
use crate::journal::{self, Client, Frame};
use crate::titles;

pub const KINDS: usize = 8;
pub const KIND_IDS: [&str; KINDS] = [
    "prompt",
    "system",
    "assistant",
    "call",
    "thinking",
    "result",
    "attachment",
    "summary",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Prompt,
    System,
    Assistant,
    Call,
    Thinking,
    Result,
    Attachment,
    Summary,
}

impl Kind {
    pub fn id(self) -> &'static str {
        KIND_IDS[self as usize]
    }
}

#[derive(Clone, Debug)]
pub struct Item {
    pub kind: Kind,
    pub tool: Option<String>,
    pub label: String,
    /// `None` when the journal does not expose a size, for example a redacted
    /// thinking block without a provider counter or a document.
    pub tokens: Option<i64>,
}

impl Item {
    pub fn json(&self) -> Value {
        json!({ "kind": self.kind.id(), "tool": self.tool, "label": self.label, "tokens": self.tokens })
    }
}

#[derive(Clone, Debug, Default)]
pub struct Sums {
    pub tokens: [i64; KINDS],
    pub unmeasured: [u32; KINDS],
    /// Message bodies the request referenced that the journal does not hold.
    pub missing: u32,
}

impl Sums {
    pub fn add(&mut self, item: &Item) {
        match item.tokens {
            Some(tokens) => self.tokens[item.kind as usize] += tokens,
            None => self.unmeasured[item.kind as usize] += 1,
        }
    }

    pub fn add_all(&mut self, other: &Self) {
        for i in 0..KINDS {
            self.tokens[i] += other.tokens[i];
            self.unmeasured[i] += other.unmeasured[i];
        }
        self.missing += other.missing;
    }

    pub fn json(&self) -> Value {
        let tokens: serde_json::Map<_, _> = KIND_IDS
            .iter()
            .zip(self.tokens)
            .map(|(k, v)| ((*k).to_owned(), json!(v)))
            .collect();
        let unmeasured: serde_json::Map<_, _> = KIND_IDS
            .iter()
            .zip(self.unmeasured)
            .filter(|(_, v)| *v > 0)
            .map(|(k, v)| ((*k).to_owned(), json!(v)))
            .collect();
        json!({ "tokens": tokens, "unsized": unmeasured, "missing": self.missing })
    }
}

/// Journal-order composition for every request.
pub struct Ordered {
    /// Items sorted by the first request that can contain them.
    pub items: Vec<(usize, Item)>,
    pub sums: Vec<Sums>,
    /// For each request, the item range that makes up its context.
    pub ranges: Vec<(usize, usize)>,
    /// The model context window recorded with each request (Codex only).
    pub windows: Vec<Option<i64>>,
    /// Messages the user sent while the agent was working, by journal offset.
    pub followups: Vec<(i64, String)>,
}

impl Ordered {
    pub fn items_for(&self, request: usize) -> impl Iterator<Item = &Item> {
        let (start, end) = self.ranges.get(request).copied().unwrap_or((0, 0));
        self.items[start..end].iter().map(|(_, item)| item)
    }
}

pub fn ordered(
    session: &Session,
    requests: &[Request],
    compactions: &[i64],
    attribution: Option<&Attribution>,
) -> Result<Ordered> {
    let bpe = o200k_base_singleton();
    let estimate = |text: &str| estimate_text(text, bpe);
    // A message recorded at offset `o` first reaches the next request whose
    // usage is recorded after it. Codex records a model's own reply and calls
    // before that request's usage, so they reach the request after it.
    let next = |offset: i64| requests.partition_point(|request| request.offset <= offset) + 1;
    let codex = session.client == Client::Codex;
    let mut items: Vec<(usize, Item)> = Vec::new();
    let mut window_marks: Vec<(i64, i64)> = Vec::new();
    // Codex reasoning is encrypted; its size comes from the producing
    // request's `reasoning_output_tokens`.
    let mut reasoning_marks: Vec<(i64, i64)> = Vec::new();
    let mut early: Vec<(i64, Item)> = Vec::new();
    let mut followups: Vec<(i64, String)> = Vec::new();
    // A Codex turn runs from `task_started` to `task_complete`; a user message
    // after the agent started working in it is a follow-up, not a new turn.
    let (mut turn_active, mut turn_worked) = (false, false);
    let mut last_prompt = -1i64;
    let epoch = |offset: i64| compactions.partition_point(|marker| *marker <= offset);
    let mut push = |request: usize,
                    kind: Kind,
                    tool: Option<String>,
                    label: String,
                    tokens: Option<i64>,
                    envelope: bool| {
        // The first request is the startup context plus the first prompt.
        // Codex's startup estimate covers its user-role envelope; model output
        // that a forked thread replays still counts.
        let first_ok = codex && !envelope;
        if (request > 1 || (request == 1 && first_ok)) && request <= requests.len() {
            items.push((
                request,
                Item {
                    kind,
                    tool,
                    label,
                    tokens,
                },
            ));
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
            // Items before the first request are history that a resumed or forked
            // thread replays into it; later model output reaches the next request.
            let crosses =
                n < requests.len() && epoch(requests[n - 1].offset) != epoch(requests[n].offset);
            // Model output reaches the request after the one that produced it,
            // unless a compaction removed it first. Output recorded before the
            // first request is sorted after the scan: replayed history or the
            // first request's own reply.
            let mut model =
                |kind: Kind, tool: Option<String>, label: String, tokens: Option<i64>| {
                    if n == 1 {
                        early.push((
                            offset,
                            Item {
                                kind,
                                tool,
                                label,
                                tokens,
                            },
                        ));
                    } else if !crosses {
                        push(n + 1, kind, tool, label, tokens, false);
                    }
                };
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
                        push(
                            n,
                            Kind::Summary,
                            None,
                            "Compaction summary".into(),
                            tokens,
                            false,
                        );
                    } else if let Some(preview) =
                        titles::recorded_prompt(session.client, &frame, line)
                    {
                        push(n, Kind::Prompt, None, preview, tokens, false);
                    } else {
                        push(
                            n,
                            Kind::System,
                            None,
                            "System or hook text".into(),
                            tokens,
                            false,
                        );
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
                                    false,
                                );
                            }
                            Some("thinking" | "redacted_thinking") => {
                                let text = block["thinking"].as_str().unwrap_or_default();
                                let tokens = (!text.is_empty()).then(|| estimate(text));
                                push(n, Kind::Thinking, None, "Thinking".into(), tokens, false);
                            }
                            Some("tool_use") => {
                                let name = block["name"].as_str().unwrap_or("tool").to_owned();
                                let label = crate::detail::describe_call(
                                    &name,
                                    &block["input"],
                                    session.cwd.as_deref(),
                                );
                                push(
                                    n,
                                    Kind::Call,
                                    Some(name),
                                    label,
                                    Some(estimate(&block["input"].to_string())),
                                    false,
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
                                    turn_worked = true;
                                    model(Kind::Assistant, None, "Assistant text".into(), tokens)
                                }
                                Some("user") => match titles::codex_transcript_prompt(&frame) {
                                    Some(label) if turn_active && turn_worked => {
                                        let label = if label
                                            .starts_with("<send_user_message_question_reply>")
                                        {
                                            "Answered the agent's question".to_owned()
                                        } else {
                                            label
                                        };
                                        followups.push((offset, label.clone()));
                                        push(
                                            n,
                                            Kind::Prompt,
                                            None,
                                            format!("Follow-up · {label}"),
                                            tokens,
                                            false,
                                        )
                                    }
                                    Some(label) => {
                                        if n == 1 {
                                            last_prompt = offset;
                                        }
                                        // The opening prompt is part of Codex's startup estimate.
                                        push(n, Kind::Prompt, None, label, tokens, n == 1)
                                    }
                                    None => push(
                                        n,
                                        Kind::System,
                                        None,
                                        "User-role context".into(),
                                        tokens,
                                        true,
                                    ),
                                },
                                _ => push(
                                    n,
                                    Kind::System,
                                    None,
                                    "Developer or system text".into(),
                                    tokens,
                                    true,
                                ),
                            }
                        }
                        Some("reasoning") => {
                            model(Kind::Thinking, None, format!("reasoning:{n}"), None)
                        }
                        Some("function_call" | "custom_tool_call") => {
                            turn_worked = true;
                            let name = value["name"].as_str().unwrap_or("tool").to_owned();
                            let input = value["arguments"]
                                .as_str()
                                .or(value["input"].as_str())
                                .unwrap_or_default();
                            model(Kind::Call, Some(name.clone()), name, Some(estimate(input)));
                        }
                        _ => {}
                    }
                }
                (Client::Codex, "compacted") => {
                    // The replacement history is the context after a compaction.
                    // Instructions and tools in it are covered by the startup
                    // estimate; kept user messages and the summary are not.
                    let Some(payload) = frame.payload else {
                        return Ok(());
                    };
                    let Ok(value) = serde_json::from_str::<Value>(payload.get()) else {
                        return Ok(());
                    };
                    for entry in value["replacement_history"]
                        .as_array()
                        .into_iter()
                        .flatten()
                    {
                        match (entry["type"].as_str(), entry["role"].as_str()) {
                            (Some("message"), Some("user")) => {
                                let text = codex_text(&entry["content"]);
                                if !text.is_empty() {
                                    push(
                                        n,
                                        Kind::Prompt,
                                        None,
                                        "Kept after compaction".into(),
                                        Some(estimate(&text)),
                                        false,
                                    );
                                }
                            }
                            (Some("message"), Some("assistant")) => {
                                let text = codex_text(&entry["content"]);
                                push(
                                    n,
                                    Kind::Summary,
                                    None,
                                    "Compaction summary".into(),
                                    Some(estimate(&text)),
                                    false,
                                );
                            }
                            (Some("compaction" | "compaction_summary"), _) => {
                                push(
                                    n,
                                    Kind::Summary,
                                    None,
                                    "Compaction summary (encrypted)".into(),
                                    None,
                                    false,
                                );
                            }
                            _ => {}
                        }
                    }
                }
                (Client::Claude, "attachment") => {
                    if memchr::memmem::find(line, b"\"queued_command\"").is_some()
                        && let Ok(value) = serde_json::from_slice::<Value>(line)
                        && value["attachment"]["type"] == "queued_command"
                        && value["attachment"]["origin"]["kind"]
                            .as_str()
                            .is_none_or(|kind| kind == "human")
                    {
                        let text = value["attachment"]["prompt"].as_str().unwrap_or_default();
                        let label = text
                            .lines()
                            .find(|line| !line.trim().is_empty())
                            .unwrap_or_default()
                            .chars()
                            .take(90)
                            .collect::<String>();
                        followups.push((offset, label.clone()));
                        push(
                            n,
                            Kind::Prompt,
                            None,
                            format!("Follow-up · {label}"),
                            Some(estimate(text)),
                            false,
                        );
                    }
                }
                (Client::Codex, "event_msg") => {
                    let Some(payload) = frame.payload else {
                        return Ok(());
                    };
                    let bytes = payload.get().as_bytes();
                    if memchr::memmem::find(bytes, b"\"task_started\"").is_some() {
                        (turn_active, turn_worked) = (true, false);
                    } else if memchr::memmem::find(bytes, b"\"task_complete\"").is_some()
                        || memchr::memmem::find(bytes, b"\"turn_aborted\"").is_some()
                    {
                        turn_active = false;
                    }
                    if memchr::memmem::find(payload.get().as_bytes(), b"reasoning_output_tokens")
                        .is_some()
                        && let Ok(value) = serde_json::from_str::<Value>(payload.get())
                        && let Some(tokens) =
                            value["info"]["last_token_usage"]["reasoning_output_tokens"].as_i64()
                    {
                        reasoning_marks.push((offset, tokens));
                    }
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

    let first_reset = requests.len() > 1 && epoch(requests[0].offset) != epoch(requests[1].offset);
    for (offset, item) in early {
        if offset > last_prompt && last_prompt >= 0 {
            if !first_reset {
                push(2, item.kind, item.tool, item.label, item.tokens, false);
            }
        } else {
            push(1, item.kind, item.tool, item.label, item.tokens, false);
        }
    }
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
                    false,
                );
            }
        }
    }
    items.sort_by_key(|(request, _)| *request);
    // Size each Codex request's reasoning once, on its first reasoning item.
    let reasoning_at = |request: usize| {
        let offset = requests.get(request.checked_sub(1)?)?.offset;
        let at = reasoning_marks.partition_point(|(mark, _)| *mark <= offset);
        at.checked_sub(1)
            .map(|i| reasoning_marks[i])
            .filter(|(mark, _)| *mark == offset)
            .map(|(_, tokens)| tokens)
    };
    let mut sized = std::collections::HashSet::new();
    for (_, item) in &mut items {
        if let Some(producer) = item
            .label
            .strip_prefix("reasoning:")
            .and_then(|n| n.parse::<usize>().ok())
        {
            item.tokens = if sized.insert(producer) {
                reasoning_at(producer)
            } else {
                Some(0)
            };
            item.label = "Reasoning (provider count)".into();
        }
    }

    let mut sums = Vec::with_capacity(requests.len());
    let mut ranges = Vec::with_capacity(requests.len());
    let mut running = Sums::default();
    let mut start = 0;
    let mut cursor = 0;
    for (i, request) in requests.iter().enumerate() {
        let n = i + 1;
        if i > 0 && epoch(requests[i - 1].offset) != epoch(request.offset) {
            running = Sums::default();
            start = items.partition_point(|(request, _)| *request < n);
            cursor = start;
        }
        while cursor < items.len() && items[cursor].0 <= n {
            running.add(&items[cursor].1);
            cursor += 1;
        }
        sums.push(running.clone());
        ranges.push((start, cursor));
    }
    let windows = requests
        .iter()
        .map(|request| {
            let at = window_marks.partition_point(|(offset, _)| *offset <= request.offset);
            at.checked_sub(1).map(|i| window_marks[i].1)
        })
        .collect();
    Ok(Ordered {
        items,
        sums,
        ranges,
        windows,
        followups,
    })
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
