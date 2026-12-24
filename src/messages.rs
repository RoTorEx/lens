//! Per-request context composition for the dashboard.
//!
//! Claude journals record each request's exact message list; `snapshot`
//! reconstructs it. Other journals fall back to journal order here: a message
//! reaches the next request whose usage is recorded after it, and a request's
//! context is every message since its compaction segment began. Text is
//! tokenized in memory with o200k and dropped; only labels, sizes and request
//! numbers leave these modules, plus a bounded assistant-reply preview that
//! only `lens mcp` message search reads.

use anyhow::Result;
use serde_json::{Value, json};
use tiktoken_rs::o200k_base_singleton;

use crate::detail::{Attribution, estimate_text};
use crate::index::{Request, Session};
use crate::journal::{self, Client, Frame, providers};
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
    /// Internal tool correlation ID, never exposed as message content.
    pub call_id: Option<String>,
    /// A bounded, whitespace-collapsed preview of assistant text, kept for
    /// `lens mcp` message search. Never part of the dashboard JSON.
    pub preview: Option<String>,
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
    pub fn total(&self) -> i64 {
        self.tokens.iter().sum()
    }

    pub fn changes_from(&self, previous: &Self) -> Value {
        let changes: serde_json::Map<_, _> = KIND_IDS
            .iter()
            .enumerate()
            .map(|(i, kind)| {
                (
                    (*kind).to_owned(),
                    json!(self.tokens[i] - previous.tokens[i]),
                )
            })
            .collect();
        Value::Object(changes)
    }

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
    /// The context window recorded by the client, when available.
    pub windows: Vec<Option<i64>>,
    /// Messages the user sent while the agent was working, by journal offset.
    pub followups: Vec<(i64, String)>,
    /// Prompts and replies that no request's context lists, with the request
    /// that received them when known: an opening prompt counted in a startup
    /// estimate (request 1), or a message after the last request (`None`).
    /// Only message search reads them.
    pub unplaced: Vec<(Option<usize>, Item)>,
}

impl Ordered {
    pub fn items_for(&self, request: usize) -> impl Iterator<Item = &Item> {
        let (start, end) = self.ranges.get(request).copied().unwrap_or((0, 0));
        self.items[start..end].iter().map(|(_, item)| item)
    }

    /// Token sums per request, grouped by the caller's classes.
    pub fn split_by<const N: usize>(&self, class: impl Fn(&Item) -> usize) -> Vec<[i64; N]> {
        let mut running = Vec::with_capacity(self.items.len() + 1);
        let mut total = [0i64; N];
        running.push(total);
        for (_, item) in &self.items {
            total[class(item)] += item.tokens.unwrap_or(0);
            running.push(total);
        }
        self.ranges
            .iter()
            .map(|&(start, end)| std::array::from_fn(|i| running[end][i] - running[start][i]))
            .collect()
    }
}

pub fn ordered(
    session: &Session,
    requests: &[Request],
    compactions: &[i64],
    attribution: Option<&Attribution>,
) -> Result<Ordered> {
    if session.client == Client::Gemini {
        // Only native request counters are available for this provider.
        return Ok(Ordered {
            items: Vec::new(),
            sums: vec![Sums::default(); requests.len()],
            ranges: vec![(0, 0); requests.len()],
            windows: vec![None; requests.len()],
            followups: Vec::new(),
            unplaced: Vec::new(),
        });
    }
    let bpe = o200k_base_singleton();
    let estimate = |text: &str| estimate_text(text, bpe);
    // A message recorded at offset `o` first reaches the next request whose
    // usage is recorded after it. Codex records a model's own reply and calls
    // before that request's usage, so they reach the request after it.
    let next = |offset: i64| requests.partition_point(|request| request.offset <= offset) + 1;
    let codex = session.client == Client::Codex;
    let native = matches!(
        session.client,
        Client::Qwen | Client::Kimi | Client::Antigravity
    );
    let mut observed: Vec<(usize, i64, Item)> = Vec::new();
    let mut replacement_offsets = std::collections::HashMap::new();
    let mut seen_codex_items = std::collections::HashSet::new();
    let mut window_marks: Vec<(i64, i64, Option<String>)> = Vec::new();
    let mut window_model = None::<String>;
    let mut window_turn = None::<String>;
    let mut pending_windows = std::collections::HashMap::<String, usize>::new();
    // Codex reasoning is encrypted; its size comes from the producing
    // request's `reasoning_output_tokens`.
    let mut reasoning_marks: Vec<(i64, i64)> = Vec::new();
    let mut early: Vec<(i64, Item)> = Vec::new();
    let mut followups: Vec<(i64, String)> = Vec::new();
    // Kimi versions can place the metering before or after the model blocks.
    let mut kimi_step = None::<String>;
    let mut kimi_sample = None;
    let mut kimi_output = Vec::new();
    // A Codex turn runs from `task_started` to `task_complete`; a user message
    // after the agent started working in it is a follow-up, not a new turn.
    let (mut turn_active, mut turn_worked) = (false, false);
    let mut last_prompt = -1i64;
    let mut unplaced = Vec::new();
    let epoch = |offset: i64| compactions.partition_point(|marker| *marker <= offset);
    let mut push = |request: usize, offset: i64, item: Item, envelope: bool| {
        // The first request is the startup context plus the first prompt.
        // Codex's startup estimate covers its user-role envelope; model output
        // that a forked thread replays still counts.
        let first_ok = !envelope
            && (codex
                || native
                || matches!(item.kind, Kind::Prompt | Kind::System | Kind::Summary));
        if (request > 1 || (request == 1 && first_ok)) && request <= requests.len() {
            observed.push((request, offset, item));
        } else if matches!(item.kind, Kind::Prompt | Kind::Assistant)
            && (request == 1 || request == requests.len() + 1)
        {
            // Search still finds a message no request's context lists: an
            // opening prompt inside a startup estimate, or the latest reply.
            unplaced.push(((request <= requests.len()).then_some(request), item));
        }
    };
    journal::scan(
        &session.path,
        session.stamp,
        0,
        session.offset,
        |offset, line| {
            let n = next(offset);
            if native {
                let markers: &[&[u8]] = if session.client == Client::Antigravity {
                    journal::antigravity::CONTEXT_RECORDS
                } else if session.client == Client::Qwen {
                    &[b"\"user\"", b"\"assistant\"", b"\"chat_compression\""]
                } else {
                    &[
                        b"\"context.append_message\"",
                        b"\"step.begin\"",
                        b"\"content.part\"",
                        b"\"usage.record\"",
                        b"\"context.apply_compaction\"",
                        b"\"turn.steer\"",
                    ]
                };
                let Some(record) = providers::read_record(line, markers) else {
                    return Ok(());
                };
                let mut output_at = None;
                let mut items = Vec::new();
                match (session.client, record["type"].as_str()) {
                    (Client::Antigravity, Some("PLANNER_RESPONSE")) => {
                        // Only a planner step with a recorded request yields output.
                        let sampled = requests
                            .binary_search_by_key(&offset, |request| request.offset)
                            .is_ok();
                        if sampled {
                            output_at = Some(offset);
                            if let Some(text) = record["content"].as_str() {
                                items.push(text_item(Kind::Assistant, text));
                            }
                        }
                    }
                    (Client::Antigravity, Some("CHECKPOINT"))
                        if compactions.binary_search(&offset).is_ok() =>
                    {
                        // The summary also lists user requests that were still
                        // waiting for a planner step.
                        replacement_offsets.insert(n, offset);
                        if let Some(summary) = record["content"].as_str() {
                            items.push(text_item(Kind::Summary, summary));
                        }
                    }
                    (Client::Antigravity, _) => {
                        items.extend(provider_inputs(session.client, &record))
                    }
                    (Client::Qwen, Some("user")) => {
                        items.extend(provider_inputs(session.client, &record));
                    }
                    (Client::Qwen, Some("assistant")) => {
                        if let Ok(i) =
                            requests.binary_search_by_key(&offset, |request| request.offset)
                        {
                            if let Some(window) = record["contextWindowSize"]
                                .as_i64()
                                .filter(|&value| value > 0)
                            {
                                window_marks.push((offset, window, requests[i].model.clone()));
                            }
                            output_at = Some(offset);
                            items.extend(qwen_items(&record["message"], Kind::Assistant));
                        }
                    }
                    (Client::Qwen, Some("system")) if record["subtype"] == "chat_compression" => {
                        let payload = &record["systemPayload"];
                        if let Some(history) = payload["compressedHistory"].as_array() {
                            replacement_offsets.insert(n, offset);
                            let summary_count =
                                payload["summaryPrefixLength"].as_u64().unwrap_or(0);
                            for (i, message) in history.iter().enumerate() {
                                let kind = if (i as u64) < summary_count {
                                    Kind::Summary
                                } else if message["role"] == "model" {
                                    Kind::Assistant
                                } else {
                                    Kind::Prompt
                                };
                                items.extend(qwen_items(message, kind));
                            }
                        }
                    }
                    (Client::Kimi, Some("context.append_message")) => {
                        items.extend(provider_inputs(session.client, &record));
                    }
                    (Client::Kimi, Some("context.append_loop_event")) => {
                        let event = &record["event"];
                        match event["type"].as_str() {
                            Some("step.begin") => {
                                kimi_step = event["uuid"].as_str().map(str::to_owned);
                                kimi_sample = None;
                                kimi_output.clear();
                            }
                            Some("content.part")
                                if event["stepUuid"]
                                    .as_str()
                                    .is_none_or(|id| Some(id) == kimi_step.as_deref()) =>
                            {
                                let item = kimi_item(&event["part"], Kind::Assistant);
                                if kimi_sample.is_some() {
                                    output_at = kimi_sample;
                                    items.extend(item);
                                } else {
                                    kimi_output.extend(item);
                                }
                            }
                            _ => {}
                        }
                    }
                    (Client::Kimi, Some("usage.record"))
                        if requests
                            .binary_search_by_key(&offset, |request| request.offset)
                            .is_ok() =>
                    {
                        kimi_sample = Some(offset);
                        output_at = Some(offset);
                        items.append(&mut kimi_output);
                    }
                    (Client::Kimi, Some("context.apply_compaction")) => {
                        replacement_offsets.insert(n, offset);
                        kimi_step = None;
                        kimi_sample = None;
                        kimi_output.clear();
                        if let Some(summary) = record["contextSummary"]
                            .as_str()
                            .or_else(|| record["summary"].as_str())
                        {
                            items.push(text_item(Kind::Summary, summary));
                        }
                    }
                    (Client::Kimi, Some("turn.steer")) => {
                        if let Some(label) = providers::prompt(session.client, &record) {
                            followups.push((offset, label));
                        }
                    }
                    _ => {}
                }
                let target = output_at.map_or(n, next);
                if output_at.is_none_or(|sample| {
                    requests
                        .get(target - 1)
                        .is_some_and(|request| epoch(request.offset) == epoch(sample))
                }) {
                    for item in items {
                        push(target, offset, item, false);
                    }
                }
                return Ok(());
            }
            let Ok(frame) = Frame::read(line) else {
                return Ok(());
            };
            if frame.sidechain {
                return Ok(());
            }
            // Items before the first request are history that a resumed or forked
            // thread replays into it; later model output reaches the next request.
            let crosses =
                n < requests.len() && epoch(requests[n - 1].offset) != epoch(requests[n].offset);
            // Model output reaches the request after the one that produced it,
            // unless a compaction removed it first. Output recorded before the
            // first request is sorted after the scan: replayed history or the
            // first request's own reply.
            let mut model = |item: Item| {
                if n == 1 {
                    early.push((offset, item));
                } else if !crosses {
                    push(n + 1, offset, item, false);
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
                            offset,
                            message_item(Kind::Summary, None, "Compaction summary".into(), tokens),
                            false,
                        );
                    } else if let Some(preview) =
                        titles::recorded_prompt(session.client, &frame, line)
                    {
                        push(
                            n,
                            offset,
                            message_item(Kind::Prompt, None, preview, tokens),
                            false,
                        );
                    } else {
                        push(
                            n,
                            offset,
                            message_item(Kind::System, None, "System or hook text".into(), tokens),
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
                                push(n, offset, assistant_item(text, Some(estimate(text))), false);
                            }
                            Some("thinking" | "redacted_thinking") => {
                                let text = block["thinking"].as_str().unwrap_or_default();
                                let tokens = (!text.is_empty()).then(|| estimate(text));
                                push(
                                    n,
                                    offset,
                                    message_item(Kind::Thinking, None, "Thinking".into(), tokens),
                                    false,
                                );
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
                                    offset,
                                    message_item(
                                        Kind::Call,
                                        Some(name),
                                        label,
                                        Some(estimate(&block["input"].to_string())),
                                    ),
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
                    if let Some(id) = value["id"].as_str().filter(|id| !id.is_empty())
                        && !seen_codex_items.insert((epoch(offset), id.to_owned()))
                    {
                        return Ok(());
                    }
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
                                    model(assistant_item(&text, tokens))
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
                                            offset,
                                            message_item(
                                                Kind::Prompt,
                                                None,
                                                format!("Follow-up · {label}"),
                                                tokens,
                                            ),
                                            false,
                                        )
                                    }
                                    Some(label) => {
                                        if n == 1 {
                                            last_prompt = offset;
                                        }
                                        // The opening prompt is part of Codex's startup estimate.
                                        push(
                                            n,
                                            offset,
                                            message_item(Kind::Prompt, None, label, tokens),
                                            n == 1,
                                        )
                                    }
                                    None => push(
                                        n,
                                        offset,
                                        message_item(
                                            Kind::System,
                                            None,
                                            "User-role context".into(),
                                            tokens,
                                        ),
                                        true,
                                    ),
                                },
                                _ => push(
                                    n,
                                    offset,
                                    message_item(
                                        Kind::System,
                                        None,
                                        "Developer or system text".into(),
                                        tokens,
                                    ),
                                    true,
                                ),
                            }
                        }
                        Some("reasoning") => model(message_item(
                            Kind::Thinking,
                            None,
                            format!("reasoning:{n}"),
                            None,
                        )),
                        Some("function_call" | "custom_tool_call") => {
                            turn_worked = true;
                            let name = value["name"].as_str().unwrap_or("tool").to_owned();
                            let input = value["arguments"]
                                .as_str()
                                .or(value["input"].as_str())
                                .unwrap_or_default();
                            model(message_item(
                                Kind::Call,
                                Some(name.clone()),
                                name,
                                Some(estimate(input)),
                            ));
                        }
                        _ => {}
                    }
                }
                (Client::Codex, "compacted") => {
                    replacement_offsets.insert(n, offset);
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
                        if let Some(id) = entry["id"].as_str().filter(|id| !id.is_empty())
                            && !seen_codex_items.insert((epoch(offset), id.to_owned()))
                        {
                            continue;
                        }
                        match (entry["type"].as_str(), entry["role"].as_str()) {
                            (Some("message"), Some("user")) => {
                                let text = codex_text(&entry["content"]);
                                if !text.is_empty() {
                                    push(
                                        n,
                                        offset,
                                        message_item(
                                            Kind::Prompt,
                                            None,
                                            "Kept after compaction".into(),
                                            Some(estimate(&text)),
                                        ),
                                        false,
                                    );
                                }
                            }
                            (Some("message"), Some("assistant")) => {
                                let text = codex_text(&entry["content"]);
                                push(
                                    n,
                                    offset,
                                    message_item(
                                        Kind::Summary,
                                        None,
                                        "Compaction summary".into(),
                                        Some(estimate(&text)),
                                    ),
                                    false,
                                );
                            }
                            (Some("compaction" | "compaction_summary"), _) => {
                                push(
                                    n,
                                    offset,
                                    message_item(
                                        Kind::Summary,
                                        None,
                                        "Compaction summary (encrypted)".into(),
                                        None,
                                    ),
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
                            offset,
                            message_item(
                                Kind::Prompt,
                                None,
                                format!("Follow-up · {label}"),
                                Some(estimate(text)),
                            ),
                            false,
                        );
                    }
                }
                (Client::Codex, "session_meta" | "turn_context") => {
                    if let Some(payload) = frame.payload
                        && let Ok(value) = serde_json::from_str::<Value>(payload.get())
                        && let Some(model) = value["model"].as_str()
                    {
                        window_model = Some(model.to_owned());
                        window_turn = value["turn_id"].as_str().map(str::to_owned);
                        if let Some(mark) = window_turn
                            .as_ref()
                            .and_then(|id| pending_windows.remove(id))
                        {
                            window_marks[mark].2 = window_model.clone();
                        }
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
                            let turn = value["turn_id"].as_str();
                            let model = if let Some(turn) =
                                turn.filter(|turn| Some(*turn) != window_turn.as_deref())
                            {
                                pending_windows.insert(turn.to_owned(), window_marks.len());
                                None
                            } else {
                                window_model.clone()
                            };
                            window_marks.push((offset, window, model));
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
                push(2, offset, item, false);
            }
        } else {
            push(1, offset, item, false);
        }
    }
    if let Some(attribution) = attribution {
        if native {
            for (i, calls) in attribution.calls_by_request.iter().enumerate() {
                if requests
                    .get(i + 1)
                    .is_some_and(|next| epoch(next.offset) == epoch(requests[i].offset))
                {
                    for call in calls {
                        push(
                            i + 2,
                            requests[i].offset,
                            message_item(
                                Kind::Call,
                                Some(call.tool.name().to_owned()),
                                call.tool.description.clone(),
                                call.argument_tokens,
                            ),
                            false,
                        );
                    }
                }
            }
        }
        for (i, outputs) in attribution.by_request.iter().enumerate() {
            for output in outputs {
                let kind = if output.has_attachments() {
                    Kind::Attachment
                } else {
                    Kind::Result
                };
                push(
                    i + 1,
                    requests[i].offset,
                    message_item(
                        kind,
                        Some(output.tool.name().to_owned()),
                        output.description(),
                        output.estimate,
                    ),
                    false,
                );
            }
        }
    }
    let mut items: Vec<_> = observed
        .into_iter()
        .filter(|(request, offset, _)| {
            replacement_offsets
                .get(request)
                .is_none_or(|last| *offset >= *last)
        })
        .map(|(request, _, item)| (request, item))
        .collect();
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
    let mut model_start = None;
    let windows = requests
        .iter()
        .enumerate()
        .map(|(i, request)| {
            if let Some(previous) = i.checked_sub(1).map(|i| &requests[i])
                && previous.model != request.model
            {
                model_start = Some(previous.offset);
            }
            let at = window_marks.partition_point(|(offset, _, _)| *offset <= request.offset);
            at.checked_sub(1)
                .map(|i| &window_marks[i])
                .filter(|(offset, _, model)| {
                    model_start.is_none_or(|start| *offset > start)
                        && (*offset == request.offset || model.is_some() && *model == request.model)
                })
                .map(|(_, window, _)| *window)
        })
        .collect();
    Ok(Ordered {
        items,
        sums,
        ranges,
        windows,
        followups,
        unplaced,
    })
}

/// Longest assistant preview kept for message search, in characters.
pub const ASSISTANT_PREVIEW_CHARS: usize = 480;

fn message_item(kind: Kind, tool: Option<String>, label: String, tokens: Option<i64>) -> Item {
    Item {
        kind,
        tool,
        label,
        tokens,
        call_id: None,
        preview: None,
    }
}

/// Assistant text keeps its generic label; the bounded preview is separate
/// so the dashboard never receives it.
fn assistant_item(text: &str, tokens: Option<i64>) -> Item {
    let prefix = &text[..text.floor_char_boundary(text.len().min(4 * ASSISTANT_PREVIEW_CHARS))];
    let words = prefix.split_whitespace().collect::<Vec<_>>().join(" ");
    Item {
        preview: (!words.is_empty()).then(|| crate::label(&words, ASSISTANT_PREVIEW_CHARS)),
        ..message_item(Kind::Assistant, None, "Assistant text".into(), tokens)
    }
}

fn text_item(kind: Kind, text: &str) -> Item {
    let tokens = Some(estimate_text(text, o200k_base_singleton()));
    let label = match kind {
        Kind::Prompt => titles::user_preview(text).unwrap_or_else(|| "User prompt".into()),
        Kind::System => "System or injected context".into(),
        Kind::Assistant => return assistant_item(text, tokens),
        Kind::Thinking => "Thinking".into(),
        Kind::Summary => "Compaction summary".into(),
        _ => kind.id().into(),
    };
    message_item(kind, None, label, tokens)
}

fn attachment_item() -> Item {
    message_item(Kind::Attachment, None, "Attachment".into(), None)
}

fn qwen_items(message: &Value, kind: Kind) -> impl Iterator<Item = Item> {
    providers::qwen_parts(message).filter_map(move |part| {
        if providers::qwen_attachment(part).is_some() {
            return Some(attachment_item());
        }
        let text = part["text"].as_str().filter(|text| !text.is_empty())?;
        let kind = if part["thought"] == true {
            Kind::Thinking
        } else {
            kind
        };
        Some(text_item(kind, text))
    })
}

fn kimi_item(part: &Value, kind: Kind) -> Option<Item> {
    match part["type"].as_str()? {
        "text" => part["text"]
            .as_str()
            .filter(|text| !text.is_empty())
            .map(|text| text_item(kind, text)),
        "think" => part["think"]
            .as_str()
            .map(|text| text_item(Kind::Thinking, text)),
        "image_url" | "audio_url" | "video_url" | "document" => Some(attachment_item()),
        _ => None,
    }
}

pub(crate) fn provider_inputs(client: Client, record: &Value) -> Vec<Item> {
    match (client, record["type"].as_str()) {
        (Client::Antigravity, Some("USER_INPUT")) => journal::antigravity::user_text(record)
            .filter(|text| !text.is_empty())
            .map(|text| text_item(Kind::Prompt, text))
            .into_iter()
            .chain(
                record["media"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|_| attachment_item()),
            )
            .collect(),
        (Client::Antigravity, Some("SYSTEM_MESSAGE")) => record["content"]
            .as_str()
            .map(|text| text_item(Kind::System, text))
            .into_iter()
            .collect(),
        (Client::Qwen, Some("user")) => {
            if providers::qwen_notifications(record).is_some() {
                // The attribution collector supplies these as background results.
                return Vec::new();
            }
            let kind = if providers::qwen_user(record) {
                Kind::Prompt
            } else {
                Kind::System
            };
            qwen_items(&record["message"], kind).collect()
        }
        (Client::Kimi, Some("context.append_message")) => {
            let message = &record["message"];
            let kind = match (message["role"].as_str(), message["origin"]["kind"].as_str()) {
                (Some("user"), Some("user") | None) => Kind::Prompt,
                (Some("assistant"), _) => Kind::Assistant,
                _ => Kind::System,
            };
            providers::kimi_contents(&message["content"])
                .filter_map(|part| kimi_item(part, kind))
                .collect()
        }
        _ => Vec::new(),
    }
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
