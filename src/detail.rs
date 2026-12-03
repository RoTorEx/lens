use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Write;
use std::path::Path;
use std::sync::LazyLock;

use anyhow::Result;
use memchr::memmem;
use regex::Regex;
use serde::Deserialize;
use serde_json::{Value, value::RawValue};
use tiktoken_rs::{CoreBPE, o200k_base_singleton};

use crate::index::{Request, Session};
use crate::journal::{self, Client, Frame, providers};
use crate::titles;

struct Call {
    offset: i64,
    location: Option<(usize, usize)>,
    tool: Tool,
}

#[derive(Clone, Debug)]
pub struct Tool {
    name: String,
    pub description: String,
}

impl Tool {
    pub fn name(&self) -> &str {
        &self.name
    }
}

#[derive(Debug)]
pub struct Output {
    id: String,
    pub tool: Tool,
    pub issuer: Option<usize>,
    pub estimate: Option<i64>,
    pub(crate) background: bool,
    attachments: Attachments,
    missing_text: bool,
}

#[derive(Debug)]
pub struct ToolCall {
    pub id: String,
    pub tool: Tool,
    pub argument_tokens: Option<i64>,
    pub result: ResultState,
    /// Estimated visible text of the linked result, when measured.
    pub estimate: Option<i64>,
    pub attachments: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResultState {
    Unobserved,
    Unlinked,
    Linked { request: usize, missing_text: bool },
}

impl Output {
    pub(crate) fn id(&self) -> &str {
        &self.id
    }

    pub fn route(&self, received: usize) -> String {
        let source = self
            .issuer
            .map_or_else(|| "—".into(), |issuer| format!("#{}", issuer + 1));
        format!("{source} → #{received}")
    }

    pub fn complete(&self) -> bool {
        !self.missing_text && self.attachments.is_empty()
    }

    pub fn has_attachments(&self) -> bool {
        !self.attachments.is_empty()
    }

    pub fn description(&self) -> String {
        let mut description = self.tool.description.clone();
        if let Some(attachments) = self.attachments.summary() {
            description.push_str(" · ");
            description.push_str(&attachments);
        }
        if self.missing_text {
            description.push_str(if self.estimate.is_some() {
                " · partial text"
            } else {
                " · text unavailable"
            });
        }
        description
    }
}

#[derive(Default)]
pub struct Attribution {
    pub by_request: Vec<Vec<Output>>,
    pub calls_by_request: Vec<Vec<ToolCall>>,
    pub prompts: Vec<Prompt>,
    pub unassigned_calls: usize,
    pub has_script_references: bool,
    pub unmatched: usize,
    pub partial: usize,
    pub(crate) unlinked_outputs: Vec<Output>,
}

pub struct Prompt {
    pub offset: i64,
    pub preview: String,
}

impl Attribution {
    fn with_requests(requests: usize) -> Self {
        Self {
            by_request: (0..requests).map(|_| Vec::new()).collect(),
            calls_by_request: (0..requests).map(|_| Vec::new()).collect(),
            ..Self::default()
        }
    }

    pub fn call_count(&self) -> usize {
        self.calls_by_request.iter().map(Vec::len).sum::<usize>() + self.unassigned_calls
    }

    pub fn reconcile_outputs(
        &mut self,
        mut target: impl FnMut(&str, Option<usize>) -> Option<usize>,
    ) {
        let previous = std::mem::take(&mut self.by_request);
        self.by_request = (0..previous.len()).map(|_| Vec::new()).collect();
        for (index, outputs) in previous.into_iter().enumerate() {
            for output in outputs {
                if let Some(request) = target(&output.id, Some(index)) {
                    self.by_request[request].push(output);
                } else {
                    self.unmatched += 1;
                    self.partial = self
                        .partial
                        .saturating_sub(usize::from(output.missing_text));
                }
            }
        }
        for output in self.unlinked_outputs.drain(..) {
            if let Some(request) = target(&output.id, None) {
                self.unmatched = self.unmatched.saturating_sub(1);
                self.partial += usize::from(output.missing_text);
                self.by_request[request].push(output);
            }
        }
    }

    pub fn largest(&self) -> Vec<(usize, &Output)> {
        let mut largest = self
            .by_request
            .iter()
            .enumerate()
            .flat_map(|(i, outputs)| outputs.iter().map(move |output| (i + 1, output)))
            .filter(|(_, output)| output.estimate.is_some_and(|tokens| tokens > 0))
            .collect::<Vec<_>>();
        largest.sort_by_key(|(_, output)| std::cmp::Reverse(output.estimate));
        largest.truncate(5);
        largest
    }
}

#[derive(Deserialize)]
struct CodexTool<'a> {
    #[serde(rename = "type")]
    kind: &'a str,
    call_id: Option<&'a str>,
    id: Option<&'a str>,
    name: Option<&'a str>,
    namespace: Option<&'a str>,
    #[serde(borrow)]
    arguments: Option<&'a RawValue>,
    #[serde(borrow)]
    input: Option<&'a RawValue>,
    #[serde(borrow)]
    output: Option<&'a RawValue>,
}

#[derive(Deserialize)]
struct ClaudeBlocks<'a> {
    id: Option<&'a str>,
    #[serde(borrow)]
    content: Option<&'a RawValue>,
}

#[derive(Deserialize)]
struct ClaudeTool<'a> {
    #[serde(rename = "type")]
    kind: &'a str,
    id: Option<&'a str>,
    tool_use_id: Option<&'a str>,
    name: Option<&'a str>,
    #[serde(rename = "is_error")]
    failed: Option<bool>,
    #[serde(borrow)]
    input: Option<&'a RawValue>,
    #[serde(borrow)]
    content: Option<&'a RawValue>,
}

pub(crate) enum ToolMark<'a> {
    Call(&'a str, &'a str, Option<&'static str>),
    Result(&'a str, Option<bool>),
}

pub(crate) fn timing_marks<'a>(client: Client, frame: &Frame<'a>) -> Vec<ToolMark<'a>> {
    match client {
        Client::Codex if frame.kind == "response_item" => {
            let Some(tool) = frame
                .payload
                .and_then(|raw| serde_json::from_str::<CodexTool<'_>>(raw.get()).ok())
            else {
                return Vec::new();
            };
            match tool.kind {
                "function_call" | "custom_tool_call" | "mcp_tool_call" => tool
                    .call_id
                    .or(tool.id)
                    .zip(tool.name)
                    .map(|(id, name)| ToolMark::Call(id, name, None)),
                "function_call_output" | "custom_tool_call_output" | "mcp_tool_call_output" => {
                    tool.call_id.map(|id| ToolMark::Result(id, None))
                }
                _ => None,
            }
            .into_iter()
            .collect()
        }
        Client::Claude if matches!(frame.kind, "user" | "assistant") => {
            let blocks = frame
                .message
                .and_then(|raw| serde_json::from_str::<ClaudeBlocks<'_>>(raw.get()).ok())
                .and_then(|message| message.content)
                .and_then(|raw| serde_json::from_str::<Vec<ClaudeTool<'_>>>(raw.get()).ok());
            blocks
                .into_iter()
                .flatten()
                .filter_map(|tool| match tool.kind {
                    "tool_use" => {
                        let name = tool.name?;
                        let check = if name == "Bash" {
                            tool.input
                                .and_then(decode_arguments)
                                .and_then(|input| simple_check(input["command"].as_str()?))
                        } else {
                            None
                        };
                        Some(ToolMark::Call(tool.id?, name, check))
                    }
                    "tool_result" => Some(ToolMark::Result(tool.tool_use_id?, tool.failed)),
                    _ => None,
                })
                .collect()
        }
        _ => Vec::new(),
    }
}

struct Collector<'a> {
    session: &'a Session,
    requests: &'a [Request],
    compactions: &'a [i64],
    sample_requests: HashMap<&'a str, usize>,
    calls: HashMap<String, Call>,
    seen_results: HashSet<String>,
    step_started: Option<i64>,
    data: Attribution,
}

impl Collector<'_> {
    fn add_call(
        &mut self,
        offset: i64,
        id: &str,
        name: &str,
        namespace: Option<&str>,
        arguments: Option<&Value>,
        issuer: Option<usize>,
    ) {
        let Entry::Vacant(entry) = self.calls.entry(id.to_owned()) else {
            return;
        };
        let references = arguments
            .filter(|_| name == "exec" && matches!(namespace, None | Some("functions")))
            .and_then(|value| value.as_str().or_else(|| value.get("code")?.as_str()))
            .map_or_else(Vec::new, script_tools);
        self.data.has_script_references |= !references.is_empty();

        let tool_name = match namespace.filter(|namespace| !namespace.is_empty()) {
            Some(namespace) => crate::label(&format!("{namespace}.{name}"), 68),
            None => crate::label(name, 68),
        };
        let description = if references.is_empty() {
            match arguments.and_then(|value| subject(name, value, self.session.cwd.as_deref())) {
                Some(subject) => format!("{tool_name} · {subject}"),
                None => tool_name.clone(),
            }
        } else {
            format!("{tool_name} ↳ {}", references.join(", "))
        };
        let tool = Tool {
            name: tool_name,
            description,
        };
        let location = if let Some(issuer) = issuer {
            let calls = &mut self.data.calls_by_request[issuer];
            let slot = calls.len();
            calls.push(ToolCall {
                id: id.to_owned(),
                tool: tool.clone(),
                argument_tokens: arguments.map(|arguments| {
                    let bpe = o200k_base_singleton();
                    match arguments {
                        Value::String(text) => estimate_text(text, bpe),
                        value => estimate_text(&value.to_string(), bpe),
                    }
                }),
                result: ResultState::Unobserved,
                estimate: None,
                attachments: false,
            });
            Some((issuer, slot))
        } else {
            self.data.unassigned_calls += 1;
            None
        };
        entry.insert(Call {
            offset,
            location,
            tool,
        });
    }

    fn add_result(&mut self, offset: i64, id: &str, measure: impl FnOnce() -> ContentMeasure) {
        if !self.seen_results.insert(id.to_owned()) {
            return;
        }
        let Some(call) = self.calls.get(id) else {
            self.data.unmatched += 1;
            return;
        };
        let request = recipient(
            self.session.client,
            self.requests,
            self.compactions,
            call.offset,
            offset,
        );
        let measure = measure();
        if request.is_some() && measure.missing_text {
            self.data.partial += 1;
        }
        let estimate = (measure.complete() || measure.tokens > 0).then_some(measure.tokens);
        if let Some((issuer, slot)) = call.location {
            let call = &mut self.data.calls_by_request[issuer][slot];
            call.result = request.map_or(ResultState::Unlinked, |request| ResultState::Linked {
                request,
                missing_text: estimate.is_none() && measure.missing_text,
            });
            call.estimate = estimate;
            call.attachments = !measure.attachments.is_empty();
        }
        let output = Output {
            id: id.to_owned(),
            tool: call.tool.clone(),
            issuer: call.location.map(|(issuer, _)| issuer),
            estimate,
            background: false,
            attachments: measure.attachments,
            missing_text: measure.missing_text,
        };
        if let Some(request) = request {
            self.data.by_request[request].push(output);
        } else {
            self.data.unmatched += 1;
            self.data.unlinked_outputs.push(output);
        }
    }

    fn qwen_background(&mut self, offset: i64, notices: Vec<providers::QwenNotification<'_>>) {
        let Some(request) = recipient(
            Client::Qwen,
            self.requests,
            self.compactions,
            offset,
            offset,
        ) else {
            return;
        };
        let bpe = o200k_base_singleton();
        for (slot, notice) in notices.into_iter().enumerate() {
            let source = notice.call_id.and_then(|id| self.calls.get(id));
            let name = "Background task output";
            let description = source.map_or_else(
                || name.to_owned(),
                |call| format!("{name} · {}", call.tool.description),
            );
            self.data.by_request[request].push(Output {
                id: format!("background:{offset}:{slot}"),
                tool: Tool {
                    name: name.into(),
                    description,
                },
                issuer: source
                    .and_then(|call| call.location)
                    .map(|(issuer, _)| issuer),
                estimate: Some(estimate_text(notice.text, bpe)),
                background: true,
                attachments: Attachments::default(),
                missing_text: false,
            });
        }
    }

    fn codex(&mut self, frame: Frame<'_>, offset: i64) {
        let Some(value) = frame.payload.filter(|_| frame.kind == "response_item") else {
            return;
        };
        let Ok(tool) = serde_json::from_str::<CodexTool<'_>>(value.get()) else {
            return;
        };
        match tool.kind {
            "function_call" | "custom_tool_call" | "mcp_tool_call" => {
                if let (Some(id), Some(name)) = (tool.call_id.or(tool.id), tool.name) {
                    self.add_call(
                        offset,
                        id,
                        name,
                        tool.namespace,
                        tool.arguments
                            .or(tool.input)
                            .and_then(decode_arguments)
                            .as_ref(),
                        issuer(Client::Codex, self.requests, self.compactions, offset),
                    );
                }
            }
            "function_call_output" | "custom_tool_call_output" | "mcp_tool_call_output" => {
                if let Some(id) = tool.call_id {
                    self.add_result(offset, id, || estimate(tool.output));
                } else {
                    self.data.unmatched += 1;
                }
            }
            _ => {}
        }
    }

    fn claude(&mut self, frame: Frame<'_>, offset: i64) {
        let Some(message) = frame
            .message
            .filter(|_| matches!(frame.kind, "user" | "assistant"))
        else {
            return;
        };
        let Ok(message) = serde_json::from_str::<ClaudeBlocks<'_>>(message.get()) else {
            return;
        };
        let Some(content) = message
            .content
            .filter(|content| content.get().starts_with('['))
        else {
            return;
        };
        let Ok(blocks) = serde_json::from_str::<Vec<ClaudeTool<'_>>>(content.get()) else {
            return;
        };
        let native_issuer = (frame.kind == "assistant")
            .then(|| frame.claude_sample(message.id, offset))
            .and_then(|sample| self.sample_requests.get(sample.as_str()).copied());
        for block in blocks {
            match block.kind {
                "tool_use" => {
                    if let (Some(id), Some(name)) = (block.id, block.name) {
                        self.add_call(
                            offset,
                            id,
                            name,
                            None,
                            block.input.and_then(decode_arguments).as_ref(),
                            native_issuer.or_else(|| {
                                issuer(Client::Claude, self.requests, self.compactions, offset)
                            }),
                        );
                    }
                }
                "tool_result" => {
                    if let Some(id) = block.tool_use_id {
                        self.add_result(offset, id, || estimate(block.content));
                    } else {
                        self.data.unmatched += 1;
                    }
                }
                _ => {}
            }
        }
    }

    fn provider(&mut self, offset: i64, line: &[u8]) {
        let client = self.session.client;
        let markers: &[&[u8]] = match client {
            Client::Antigravity => &[b"\"USER_INPUT\"", b"\"PLANNER_RESPONSE\""],
            Client::Qwen => &[b"\"assistant\"", b"\"user\"", b"\"tool_result\""],
            Client::Kimi => &[
                b"\"turn.prompt\"",
                b"\"turn.steer\"",
                b"\"tool.call\"",
                b"\"tool.result\"",
                b"\"step.begin\"",
            ],
            _ => return,
        };
        let Some(record) = providers::read_record(line, markers) else {
            return;
        };
        if client == Client::Qwen
            && let Some(notices) = providers::qwen_notifications(&record)
        {
            self.qwen_background(offset, notices);
            return;
        }
        if let Some(preview) = providers::prompt(client, &record) {
            self.data.prompts.push(Prompt { offset, preview });
        }
        if client == Client::Antigravity {
            // These calls have a position but no native result IDs.
            if let Some(calls) = record["tool_calls"].as_array()
                && let Ok(issuer) = self
                    .requests
                    .binary_search_by_key(&offset, |request| request.offset)
            {
                for (ordinal, call) in calls.iter().enumerate() {
                    if let Some(name) = call["name"].as_str() {
                        let slot = format!("{}:call:{ordinal}", self.requests[issuer].sample);
                        self.add_call(offset, &slot, name, None, call.get("args"), Some(issuer));
                    }
                }
            }
            return;
        }
        if client == Client::Kimi && record["event"]["type"] == "step.begin" {
            self.step_started = Some(offset);
        }
        for event in providers::tool_events(client, &record) {
            match event {
                providers::ToolEvent::Call {
                    id,
                    name,
                    arguments,
                } => {
                    let issued = if client == Client::Qwen {
                        record["uuid"]
                            .as_str()
                            .and_then(|sample| self.sample_requests.get(sample).copied())
                            .or_else(|| {
                                self.requests
                                    .binary_search_by_key(&offset, |request| request.offset)
                                    .ok()
                            })
                    } else {
                        issuer(client, self.requests, self.compactions, offset).filter(|&i| {
                            self.step_started
                                .is_some_and(|start| self.requests[i].offset > start)
                        })
                    };
                    self.add_call(offset, id, name, None, arguments, issued);
                }
                providers::ToolEvent::Result {
                    id, output, parts, ..
                } => {
                    self.add_result(offset, id, || {
                        let mut measure = ContentMeasure::inspect(output);
                        for part in parts.and_then(Value::as_array).into_iter().flatten() {
                            measure.add(Some(part));
                        }
                        measure
                    });
                }
            }
        }
    }
}

fn epoch(compactions: &[i64], offset: i64) -> usize {
    compactions.partition_point(|marker| *marker <= offset)
}

fn issuer(
    client: Client,
    requests: &[Request],
    compactions: &[i64],
    called_at: i64,
) -> Option<usize> {
    let after = requests.partition_point(|request| request.offset <= called_at);
    let index = match client {
        Client::Codex => after,
        Client::Claude | Client::Qwen | Client::Kimi | Client::Antigravity | Client::Gemini => {
            after.checked_sub(1)?
        }
    };
    let request = requests.get(index)?;
    (epoch(compactions, request.offset) == epoch(compactions, called_at)).then_some(index)
}

fn recipient(
    client: Client,
    requests: &[Request],
    compactions: &[i64],
    called_at: i64,
    returned_at: i64,
) -> Option<usize> {
    if called_at > returned_at {
        return None;
    }
    let after_result = requests.partition_point(|request| request.offset <= returned_at);
    let next = if client == Client::Codex {
        // Codex can record a call and its output before the usage for the
        // request that issued it. That request could not see its own result.
        let issuer = requests.partition_point(|request| request.offset <= called_at);
        after_result.max(issuer + 1)
    } else {
        after_result
    };
    let request = requests.get(next)?;
    let target_epoch = epoch(compactions, request.offset);
    (epoch(compactions, returned_at) == target_epoch
        && epoch(compactions, called_at) == target_epoch)
        .then_some(next)
}

pub fn collect(
    session: &Session,
    requests: &[Request],
    compactions: &[i64],
) -> Result<Attribution> {
    if session.client == Client::Gemini {
        anyhow::bail!("Gemini CLI tool attribution is unavailable");
    }
    let mut collector = Collector {
        session,
        requests,
        compactions,
        sample_requests: if matches!(session.client, Client::Claude | Client::Qwen) {
            requests
                .iter()
                .enumerate()
                .map(|(i, r)| (r.sample.as_str(), i))
                .collect()
        } else {
            HashMap::new()
        },
        calls: HashMap::new(),
        seen_results: HashSet::new(),
        step_started: None,
        data: Attribution::with_requests(requests.len()),
    };
    let filters = match session.client {
        Client::Codex => Some((
            memmem::Finder::new(b"_call"),
            memmem::Finder::new(b"\"user_message\""),
        )),
        Client::Claude => Some((
            memmem::Finder::new(b"\"tool_"),
            memmem::Finder::new(b"\"user\""),
        )),
        Client::Qwen | Client::Kimi | Client::Antigravity | Client::Gemini => None,
    };
    let mut transcript_prompts = Vec::new();
    let codex_user = memmem::Finder::new(b"\"user\"");
    journal::scan(
        &session.path,
        session.stamp,
        0,
        session.offset,
        |offset, line| {
            let Some((tool_lines, prompt_lines)) = &filters else {
                collector.provider(offset, line);
                return Ok(());
            };
            let has_tools = tool_lines.find(line).is_some();
            let has_prompt = prompt_lines.find(line).is_some();
            let possible_transcript =
                session.client == Client::Codex && codex_user.find(line).is_some();
            if (has_tools || has_prompt || possible_transcript)
                && let Ok(frame) = Frame::read(line)
                && !frame.sidechain
            {
                if has_prompt
                    && let Some(preview) = titles::recorded_prompt(session.client, &frame, line)
                {
                    collector.data.prompts.push(Prompt { offset, preview });
                }
                if possible_transcript
                    && frame.kind == "response_item"
                    && let Some(preview) = titles::codex_transcript_prompt(&frame)
                {
                    transcript_prompts.push(Prompt { offset, preview });
                }
                if has_tools {
                    match session.client {
                        Client::Codex => collector.codex(frame, offset),
                        Client::Claude => collector.claude(frame, offset),
                        Client::Qwen | Client::Kimi | Client::Antigravity | Client::Gemini => {
                            unreachable!("handled before legacy filtering")
                        }
                    }
                }
            }
            Ok(())
        },
    )?;
    if !transcript_prompts.is_empty() {
        let next_request = |offset| requests.partition_point(|request| request.offset < offset);
        let explicit: HashSet<_> = collector
            .data
            .prompts
            .iter()
            .map(|prompt| next_request(prompt.offset))
            .collect();
        collector.data.prompts.extend(
            transcript_prompts
                .into_iter()
                .filter(|prompt| !explicit.contains(&next_request(prompt.offset))),
        );
        collector.data.prompts.sort_by_key(|prompt| prompt.offset);
    }
    for outputs in &mut collector.data.by_request {
        outputs.sort_by_key(|output| std::cmp::Reverse(output.estimate));
    }
    Ok(collector.data)
}

pub fn call_summary(calls: &[ToolCall]) -> String {
    let mut counts = BTreeMap::new();
    for call in calls {
        *counts.entry(&call.tool.description).or_insert(0) += 1;
    }
    counts
        .into_iter()
        .map(|(description, count)| {
            if count == 1 {
                description.clone()
            } else {
                format!("{description} ×{count}")
            }
        })
        .collect::<Vec<_>>()
        .join("  ·  ")
}

pub struct RequestChange {
    pub compacted: bool,
    pub model_changed: bool,
    pub delta: Option<i64>,
    pub tool_tokens: Option<i64>,
    pub unattributed: Option<i64>,
}

pub fn request_change(
    previous: Option<&Request>,
    request: &Request,
    outputs: Option<&[Output]>,
    compactions: &[i64],
) -> RequestChange {
    let compacted = previous.is_some_and(|previous| {
        epoch(compactions, previous.offset) != epoch(compactions, request.offset)
    });
    let model_changed = previous.is_some_and(|previous| previous.model != request.model);
    let delta = previous.map(|previous| request.usage.input - previous.usage.input);
    let tool_tokens = outputs.and_then(|outputs| {
        outputs
            .iter()
            .filter_map(|output| output.estimate)
            .reduce(i64::saturating_add)
    });
    let unattributed = delta
        .filter(|&growth| growth > 0 && !compacted && !model_changed && outputs.is_some())
        .map(|growth| growth.saturating_sub(tool_tokens.unwrap_or(0)));
    RequestChange {
        compacted,
        model_changed,
        delta,
        tool_tokens,
        unattributed,
    }
}

pub fn comparable_rise(previous: &Request, current: &Request, compactions: &[i64]) -> Option<i64> {
    if previous.usage.input == 0 || previous.model.is_none() || previous.at > current.at {
        return None;
    }
    let change = request_change(Some(previous), current, None, compactions);
    change
        .delta
        .filter(|&delta| delta > 0 && !change.compacted && !change.model_changed)
}

fn decode_arguments(raw: &RawValue) -> Option<Value> {
    let value: Value = serde_json::from_str(raw.get()).ok()?;
    Some(match value {
        Value::String(nested) => serde_json::from_str(&nested).unwrap_or(Value::String(nested)),
        _ => value,
    })
}

/// The label Lens shows for a call: the tool name and its redacted subject.
pub(crate) fn describe_call(tool: &str, arguments: &Value, cwd: Option<&str>) -> String {
    match subject(tool, arguments, cwd) {
        Some(subject) => format!("{tool} · {subject}"),
        None => tool.to_owned(),
    }
}

fn subject(tool: &str, value: &Value, cwd: Option<&str>) -> Option<String> {
    // A skill call names an installed skill; its arguments stay unread.
    if tool == "Skill" {
        return value
            .get("skill")
            .and_then(Value::as_str)
            .filter(|name| !name.trim().is_empty())
            .map(|name| crate::label(name.trim(), 120));
    }
    if let Some(file) = value
        .get("file_path")
        .or_else(|| value.get("path"))
        .and_then(Value::as_str)
    {
        let path = Path::new(file);
        let display = if path.is_absolute() {
            cwd.and_then(|cwd| path.strip_prefix(cwd).ok())
                .filter(|relative| !relative.as_os_str().is_empty())
                .or_else(|| path.file_name().map(Path::new))
                .unwrap_or(path)
        } else {
            path
        };
        return Some(crate::label(&display.to_string_lossy(), 4096));
    }
    if matches!(
        tool,
        "Bash"
            | "Shell"
            | "shell"
            | "shell_command"
            | "exec_command"
            | "run_shell_command"
            | "run_terminal_command"
            | "Terminal"
    ) {
        return value
            .get("command")
            .or_else(|| value.get("cmd"))
            .and_then(Value::as_str)
            .and_then(command_label);
    }
    None
}

fn script_tools(source: &str) -> Vec<String> {
    // The journal holds the script and its combined result. Skip quoted
    // strings and comments and keep only the names the script refers to.
    static REFERENCES: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r#"(?s)"(?:[^"\\]|\\.)*"|'(?:[^'\\]|\\.)*'|\x60(?:[^\x60\\]|\\.)*\x60"#,
            r"|//[^\r\n]*|/\*.*?\*/",
            r"|\btools\s*\.\s*([a-zA-Z_][a-zA-Z0-9_]*)\s*\("
        ))
        .expect("static script reference pattern")
    });
    let mut seen = HashSet::new();
    REFERENCES
        .captures_iter(source)
        .filter_map(|captures| {
            let name = captures.get(1)?.as_str();
            let rest = &source[captures.get(0)?.end()..];
            let command = (name == "exec_command")
                .then(|| literal_command(rest))
                .flatten();
            let display = command.unwrap_or_else(|| {
                let name = name.strip_prefix("mcp__codex_apps__").unwrap_or(name);
                crate::label(&name.replace("__", "."), 68)
            });
            seen.insert(display.clone()).then_some(display)
        })
        .collect()
}

fn literal_command(arguments: &str) -> Option<String> {
    let object = arguments.trim_start().strip_prefix('{')?.trim_start();
    let (key, value) = object.split_once(':')?;
    if !matches!(key.trim(), "cmd" | "\"cmd\"" | "'cmd'" | "command") {
        return None;
    }
    let value = value.trim_start();
    let quote = value.chars().next()?;
    if !matches!(quote, '"' | '\'' | '\x60') {
        return None;
    }
    let (command, _) = value[1..].split_once(quote)?;
    command_label(command)
}

fn command_label(command: &str) -> Option<String> {
    // Only show an executable and a recognized subcommand. Arguments and
    // environment assignments can contain credentials or private data.
    let mut words = command.split_whitespace();
    let first = words.find(|word| !word.contains('='))?;
    let base = Path::new(first).file_name()?.to_str()?;
    let executables = [
        "bash",
        "bundle",
        "bun",
        "cargo",
        "cat",
        "clang",
        "cmake",
        "codex",
        "curl",
        "deno",
        "docker",
        "find",
        "git",
        "go",
        "grep",
        "head",
        "jq",
        "ls",
        "make",
        "mvn",
        "node",
        "npm",
        "npx",
        "php",
        "pip",
        "pnpm",
        "pytest",
        "python",
        "python3",
        "readlink",
        "rg",
        "ruby",
        "rustc",
        "sed",
        "sh",
        "sort",
        "swift",
        "tail",
        "uv",
        "wc",
        "xcodebuild",
        "yarn",
        "zsh",
    ];
    if !executables.contains(&base) {
        return None;
    }
    let subcommands = [
        "build",
        "check",
        "clippy",
        "diff",
        "exec",
        "fetch",
        "fmt",
        "install",
        "lint",
        "list",
        "log",
        "ls-files",
        "run",
        "show",
        "status",
        "test",
        "typecheck",
    ];
    match words.next() {
        Some(subcommand) if subcommands.contains(&subcommand) => {
            Some(format!("{base} {subcommand}"))
        }
        _ => Some(base.to_owned()),
    }
}

pub(crate) fn recorded_check(command: &Value) -> Option<&'static str> {
    if let Some(script) = command.as_str() {
        return simple_check(script);
    }
    let argv: Vec<_> = command
        .as_array()?
        .iter()
        .map(Value::as_str)
        .collect::<Option<_>>()?;
    match argv.as_slice() {
        [shell, "-c" | "-lc", script]
            if matches!(
                Path::new(shell).file_name()?.to_str()?,
                "sh" | "bash" | "zsh"
            ) =>
        {
            simple_check(script)
        }
        args => check_args(args),
    }
}

fn simple_check(script: &str) -> Option<&'static str> {
    // A compound shell command has one outcome for the whole script.
    // Only name a check when the recorded exit belongs to that command.
    let script = script.trim();
    if script.contains(['\n', '\r', ';', '|', '&', '<', '>', '$', '`']) {
        return None;
    }
    let words = shlex::split(script)?;
    let args: Vec<_> = words.iter().map(String::as_str).collect();
    check_args(&args)
}

fn check_args(args: &[&str]) -> Option<&'static str> {
    let (program, args) = args.split_first()?;
    let name = Path::new(program).file_name()?.to_str()?;
    let args = match args.first() {
        Some(toolchain) if name == "cargo" && toolchain.starts_with('+') => &args[1..],
        _ => args,
    };
    if args
        .iter()
        .any(|arg| matches!(*arg, "-h" | "--help" | "--version" | "--dry-run"))
    {
        return None;
    }
    match (name, args) {
        ("make", [target @ ("check" | "lint"), overrides @ ..])
            if overrides.iter().all(|arg| {
                arg.split_once('=').is_some_and(|(key, _)| {
                    !key.is_empty()
                        && !matches!(key, "MAKEFLAGS" | "MFLAGS" | "GNUMAKEFLAGS")
                        && key.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
                })
            }) =>
        {
            Some(if *target == "check" {
                "make check"
            } else {
                "make lint"
            })
        }
        ("cargo", ["clippy", ..]) => Some("cargo clippy"),
        ("cargo", ["fmt", rest @ ..]) if rest.contains(&"--check") => Some("cargo fmt --check"),
        ("npm", ["run", "lint"]) => Some("npm run lint"),
        ("pnpm", ["lint"] | ["run", "lint"]) => Some("pnpm lint"),
        ("yarn", ["lint"] | ["run", "lint"]) => Some("yarn lint"),
        ("ruff", ["check", ..]) => Some("ruff check"),
        _ => None,
    }
}

fn estimate(raw: Option<&RawValue>) -> ContentMeasure {
    let content = raw.and_then(|raw| serde_json::from_str(raw.get()).ok());
    ContentMeasure::inspect(content.as_ref())
}

fn attachment_kind(block: &Value) -> Option<&'static str> {
    let media_type = block.pointer("/source/media_type").and_then(Value::as_str);
    if let Some(media_type) = providers::qwen_attachment(block) {
        return Some(match media_type {
            "application/pdf" => "PDF",
            mime if mime.starts_with("image/") => image_name(Some(mime)),
            _ => "attachment",
        });
    }
    match block["type"].as_str()? {
        "image" | "input_image" | "output_image" | "image_url" => Some(image_name(media_type)),
        "document" if media_type == Some("application/pdf") => Some("PDF"),
        "document" => Some("document"),
        "audio_url" => Some("audio attachment"),
        "video_url" => Some("video attachment"),
        _ => None,
    }
}

fn image_name(media_type: Option<&str>) -> &'static str {
    match media_type {
        Some("image/png") => "PNG image",
        Some("image/jpeg") => "JPEG image",
        Some("image/gif") => "GIF image",
        Some("image/webp") => "WebP image",
        _ => "image",
    }
}

#[derive(Debug, Default)]
pub(crate) struct Attachments(BTreeMap<&'static str, i64>);

impl Attachments {
    fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(crate) fn merge(&mut self, other: &Self, copies: i64) {
        for (&kind, &count) in &other.0 {
            *self.0.entry(kind).or_default() += count * copies;
        }
    }

    pub(crate) fn summary(&self) -> Option<String> {
        (!self.is_empty()).then(|| {
            self.0
                .iter()
                .map(|(&kind, &count)| {
                    let plural = if count == 1 { "" } else { "s" };
                    format!("{} {kind}{plural}", crate::grouped(count))
                })
                .collect::<Vec<_>>()
                .join(" · ")
        })
    }
}

pub(crate) fn linked_attachments(outputs: &[Output]) -> Option<String> {
    let mut attachments = Attachments::default();
    for output in outputs {
        attachments.merge(&output.attachments, 1);
    }
    attachments.summary()
}

#[derive(Default)]
pub(crate) struct ContentMeasure {
    pub tokens: i64,
    pub attachments: Attachments,
    pub missing_text: bool,
}

impl ContentMeasure {
    pub fn inspect(value: Option<&Value>) -> Self {
        let mut measure = Self::default();
        measure.add(value);
        measure
    }

    pub fn complete(&self) -> bool {
        !self.missing_text && self.attachments.is_empty()
    }

    fn add(&mut self, value: Option<&Value>) {
        match value {
            Some(Value::String(text)) => {
                self.tokens += estimate_text(text, o200k_base_singleton());
            }
            Some(Value::Array(items)) => {
                for item in items {
                    self.add(Some(item));
                }
            }
            Some(block @ Value::Object(_)) => {
                if let Some(kind) = attachment_kind(block) {
                    *self.attachments.0.entry(kind).or_default() += 1;
                } else if matches!(
                    block.get("type").and_then(Value::as_str),
                    Some("text" | "input_text" | "output_text") | None
                ) {
                    self.add(block.get("text"));
                } else {
                    self.missing_text = true;
                }
            }
            _ => self.missing_text = true,
        }
    }
}

pub fn estimate_text(mut text: &str, bpe: &CoreBPE) -> i64 {
    // Bound the tokenizer's work on a single long line. Chunk boundaries can affect merges.
    let mut count = 0;
    while !text.is_empty() {
        let end = text.floor_char_boundary(text.len().min(32 * 1024));
        let (chunk, tail) = text.split_at(end);
        count += bpe.encode_ordinary(chunk).len() as i64;
        text = tail;
    }
    count
}

pub fn show(
    out: &mut dyn Write,
    session: &Session,
    requests: &[Request],
    compactions: &[i64],
) -> Result<()> {
    writeln!(
        out,
        "{}  {}  {}",
        session.client.name(),
        crate::label(session.project(), 50),
        crate::label(&session.key, 80),
    )?;
    if requests.is_empty() {
        writeln!(out, "This journal contains no usable model usage counters.")?;
        return Ok(());
    }

    let (data, readable) = match collect(session, requests, compactions) {
        Ok(data) => (data, true),
        Err(_) => {
            if session.client == Client::Gemini {
                writeln!(out, "Gemini CLI tool attribution is unavailable.")?;
            } else {
                writeln!(
                    out,
                    "Tool output is unavailable because the indexed journal could not be read."
                )?;
            }
            (Attribution::with_requests(requests.len()), false)
        }
    };

    writeln!(
        out,
        "\nRequest counts are from client journals. Tool sizes estimate visible output text."
    )?;
    writeln!(
        out,
        "Unattributed growth subtracts visible tool text from a positive input change within the same model and context segment."
    )?;
    writeln!(
        out,
        "A negative balance means the tool estimate exceeds the change."
    )?;
    let largest = data.largest();
    if !largest.is_empty() {
        writeln!(
            out,
            "\nLargest tool results (called → received, estimated tokens)"
        )?;
        for (request, output) in largest {
            write!(out, "  {:<14}  ", output.route(request))?;
            write_output(out, output)?;
        }
    }
    if data.has_script_references {
        writeln!(
            out,
            "  ↳ Tool names found in a script. Its result has a combined estimate."
        )?;
    }
    writeln!(
        out,
        "\n{:>4}  {:<14}  {:>10}  {:>10}  {:>10}  {:>12}  {:>11}  {:>14}",
        "#",
        "TIME",
        "INPUT",
        "CACHE READ",
        "OUTPUT",
        "INPUT CHANGE",
        "TOOL TEXT ~",
        "UNATTRIBUTED ~",
    )?;

    let mut totals = BTreeMap::<&str, i64>::new();
    let mut prev: Option<&Request> = None;
    for (i, (request, outputs)) in requests.iter().zip(&data.by_request).enumerate() {
        let change = request_change(prev, request, readable.then_some(outputs), compactions);
        let time = crate::local(request.at, "%m-%d %H:%M:%S");
        if change.compacted {
            writeln!(out, "      [context compacted]")?;
        }
        if change.model_changed {
            let model = request.model.as_deref().unwrap_or("unknown");
            writeln!(out, "      [model changed to {}]", crate::label(model, 35))?;
        }
        writeln!(
            out,
            "{:>4}  {:<14}  {:>10}  {:>10}  {:>10}  {:>12}  {:>11}  {:>14}",
            i + 1,
            time,
            crate::grouped(request.usage.input),
            crate::number(request.usage.cached),
            crate::grouped(request.usage.output),
            change.delta.map_or_else(|| "—".to_owned(), crate::signed),
            crate::number(change.tool_tokens),
            crate::number(change.unattributed),
        )?;
        for output in outputs.iter().take(3) {
            write!(out, "      ")?;
            write_output(out, output)?;
        }
        if outputs.len() > 3 {
            writeln!(out, "      {} more tool results", outputs.len() - 3)?;
        }
        let called = call_summary(&data.calls_by_request[i]);
        if !called.is_empty() {
            writeln!(out, "      Called  {called}")?;
        }
        for output in outputs {
            if let Some(estimate) = output.estimate {
                *totals.entry(&output.tool.name).or_default() += estimate;
            }
        }
        prev = Some(request);
    }

    if !totals.is_empty() {
        let mut totals = totals.into_iter().collect::<Vec<_>>();
        totals.sort_by_key(|(_, estimate)| std::cmp::Reverse(*estimate));
        writeln!(out, "\nEstimated tool output by tool")?;
        for (tool, estimate) in totals {
            writeln!(out, "  ~{:>10}  {tool}", crate::grouped(estimate))?;
        }
    }
    if data.unmatched > 0 || data.partial > 0 {
        writeln!(
            out,
            "\n{} tool result(s) lack a matching request. {} lack some or all visible text.",
            data.unmatched, data.partial,
        )?;
    }
    if data.unassigned_calls > 0 {
        writeln!(
            out,
            "{} observed call(s) lack a matching request.",
            data.unassigned_calls
        )?;
    }
    if session.bad_records > 0 {
        writeln!(out, "{} unreadable journal record(s).", session.bad_records)?;
    }
    Ok(())
}

pub(crate) fn write_output(out: &mut dyn Write, output: &Output) -> std::io::Result<()> {
    let size = output.estimate.map_or_else(
        || "        —".to_owned(),
        |estimate| format!("~{:>8}", crate::grouped(estimate)),
    );
    writeln!(out, "{size}  {}", output.description())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::journal::Usage;

    fn requests(offsets: &[i64]) -> Vec<Request> {
        offsets
            .iter()
            .map(|&offset| Request {
                sample: offset.to_string(),
                offset,
                at: None,
                model: None,
                usage: Usage {
                    input: 0,
                    cached: None,
                    output: 0,
                },
            })
            .collect()
    }

    #[test]
    fn receipt_follows_the_codex_issuing_request() {
        let requests = requests(&[10, 30, 60, 90]);
        assert_eq!(issuer(Client::Codex, &requests, &[], 20), Some(1));
        assert_eq!(issuer(Client::Claude, &requests, &[], 20), Some(0));
        assert_eq!(issuer(Client::Codex, &requests, &[22], 20), None);
        assert_eq!(issuer(Client::Claude, &requests, &[15], 20), None);
        assert_eq!(recipient(Client::Codex, &requests, &[], 20, 25), Some(2));
        assert_eq!(recipient(Client::Codex, &requests, &[], 20, 40), Some(2));
        assert_eq!(recipient(Client::Claude, &requests, &[], 20, 25), Some(1));
        assert_eq!(recipient(Client::Codex, &requests, &[45], 20, 40), None);
        assert_eq!(recipient(Client::Codex, &requests, &[], 67, 69), None);
    }

    #[test]
    fn command_labels_discard_arguments_and_assignments() {
        assert_eq!(
            command_label("ENV_TOKEN=secret /usr/local/bin/npm test --token=hidden").as_deref(),
            Some("npm test"),
        );
        assert_eq!(command_label("unknown-with-private-name --arg"), None);
    }

    #[test]
    fn estimates_use_text_and_identify_images() {
        let raw = RawValue::from_string(
            r#"[{"type":"input_text","text":"Hello world"},{"type":"input_image","image_url":"opaque"}]"#
                .to_owned(),
        )
        .unwrap();
        let measure = estimate(Some(&raw));
        assert_eq!(measure.tokens, 2);
        assert_eq!(measure.attachments.summary().as_deref(), Some("1 image"));
        assert!(!measure.complete());
        assert!(!measure.missing_text);
    }

    #[test]
    fn skill_calls_are_labelled_with_the_skill_name_only() {
        let arguments = serde_json::json!({ "skill": "dataviz", "args": "private request text" });
        assert_eq!(describe_call("Skill", &arguments, None), "Skill · dataviz");
        assert_eq!(
            describe_call("Skill", &serde_json::json!({ "skill": " " }), None),
            "Skill"
        );
        assert_eq!(
            describe_call("Skill", &serde_json::json!({}), None),
            "Skill"
        );
    }
}
