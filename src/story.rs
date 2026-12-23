//! One session as the dashboard shows it: iterations, the requests inside
//! them, what filled the context of each request, and the calls.
//!
//! An iteration is one prompt and every request until the next one. Figures
//! come from the indexed counters and the same attribution as the evidence
//! views; this module adds times, outcomes and the split by destination.
//! Nothing here is stored: only numbers derived from a story reach the index.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use anyhow::Result;
use memchr::memmem::find;
use serde::Deserialize;
use serde_json::{Value, json};
use tiktoken_rs::o200k_base_singleton;

use crate::detail::{self, Attribution, ToolMark, estimate_text};
use crate::index::{Request, Session};
use crate::journal::{self, Client, Frame, providers};
use crate::mask::mask;
use crate::messages::{Item, Kind, Ordered};
use crate::overview::IDLE_GAP_MS;
use crate::snapshot::Snapshot;
use crate::web::{digest, result_route};

pub const CLASSES: usize = 10;
/// What filled a context: instructions, results by destination, the messages
/// themselves, and the part no log record explains.
pub const CLASS_IDS: [&str; CLASSES] = [
    "start", "shell", "files", "browser", "apps", "web", "agents", "other", "chat", "gap",
];
const START: usize = 0;
const SHELL: usize = 1;
const FILES: usize = 2;
const BROWSER: usize = 3;
const APPS: usize = 4;
const WEB: usize = 5;
pub const AGENTS: usize = 6;
const OTHER: usize = 7;
const CHAT: usize = 8;
const GAP: usize = 9;

pub type Split = [i64; CLASSES];

/// Where a tool call goes, from its name alone.
pub fn destination(tool: &str) -> usize {
    let name = tool.to_ascii_lowercase();
    let has = |words: &[&str]| words.iter().any(|word| name.contains(word));
    let is = |names: &[&str]| names.contains(&name.as_str());
    if is(&[
        "agent",
        "task",
        "spawn_agent",
        "wait_agent",
        "close_agent",
        "resume_agent",
        "followup_task",
        "agentswarm",
    ]) || name.starts_with("collaboration.")
    {
        AGENTS
    } else if has(&["chrome", "browser", "playwright", "puppeteer", "computer"]) {
        BROWSER
    } else if is(&[
        "bash",
        "shell",
        "shell_command",
        "exec_command",
        "run_shell_command",
        "run_terminal_command",
        "run_command",
        "terminal",
        "write_stdin",
        "bashoutput",
        "killshell",
        "taskoutput",
        "taskstop",
        "monitor",
        "exec",
        "wait",
        "command_status",
    ]) {
        SHELL
    } else if is(&[
        "websearch",
        "webfetch",
        "web_search",
        "web_fetch",
        "google_web_search",
        "search_web",
        "read_url_content",
        "fetchurl",
        "web__run",
        "web.run",
        "image_gen",
    ]) {
        WEB
    } else if is(&[
        "read",
        "write",
        "edit",
        "multiedit",
        "notebookedit",
        "grep",
        "glob",
        "ls",
        "apply_patch",
        "view_image",
        "strreplacefile",
        "writefile",
        "readfile",
        "readmediafile",
        "list_directory",
        "read_file",
        "read_many_files",
        "write_file",
        "write_to_file",
        "replace",
        "replace_file_content",
        "multi_replace_file_content",
        "view_file",
        "list_dir",
        "grep_search",
        "find_by_name",
        "search_file_content",
    ]) {
        FILES
    } else if name.starts_with("mcp__") || name.contains('.') || name.contains("__") {
        APPS
    } else {
        OTHER
    }
}

/// Codex runs a script per call. Its label lists what the script refers to;
/// the first reference decides, a plain command label is a shell command.
fn labelled_destination(tool: &str, label: &str) -> usize {
    let Some((_, references)) = label.split_once('↳') else {
        return destination(tool);
    };
    let first = references.split(", ").next().unwrap_or_default().trim();
    match destination(first) {
        OTHER => SHELL,
        found => found,
    }
}

fn class(item: &Item) -> usize {
    match (item.kind, item.tool.as_deref()) {
        (Kind::System, _) => START,
        (Kind::Result | Kind::Attachment, Some(tool)) => labelled_destination(tool, &item.label),
        _ => CHAT,
    }
}

/// Makes the estimates and the provider's counter agree: a shortfall is the
/// unexplained part, an overshoot scales the estimates down.
fn fit(mut split: Split, input: i64) -> Split {
    let known: i64 = split.iter().sum();
    if known > input {
        let ratio = input as f64 / known as f64;
        for value in &mut split {
            *value = (*value as f64 * ratio) as i64;
        }
    }
    split[GAP] = input - split.iter().sum::<i64>();
    split
}

fn mcp_name(tool: &str) -> Option<String> {
    let (server, name) = tool.strip_prefix("mcp__")?.split_once("__")?;
    let server = server
        .strip_prefix("claude_ai_")
        .unwrap_or(server)
        .replace('_', " ");
    Some(format!("{server} · {name}"))
}

pub fn target(tool: &str, description: &str, to: usize) -> String {
    let subject = description
        .split_once(" · ")
        .filter(|(name, _)| *name == tool)
        .map(|(_, subject)| subject);
    if let Some((_, references)) = description.split_once('↳') {
        return crate::label(references.trim(), 120);
    }
    match (subject, to) {
        (Some(subject), SHELL) => subject.to_owned(),
        (None, SHELL) if matches!(tool, "Bash" | "Shell" | "shell" | "exec_command") => {
            "Command".into()
        }
        (Some(subject), _) => format!("{tool} {subject}"),
        _ => mcp_name(tool).unwrap_or_else(|| tool.to_owned()),
    }
}

pub struct Call {
    pub key: String,
    /// The log's own ID and the records that hold the call and its result.
    pub id: String,
    pub offset: i64,
    pub result: Option<i64>,
    pub at: Option<i64>,
    pub took: Option<i64>,
    pub failed: Option<bool>,
    pub exit: Option<i64>,
    pub to: usize,
    pub target: String,
    pub request: usize,
    pub sent: Option<i64>,
    pub returned: Option<i64>,
    /// First request that read the result, and how many did.
    pub first_read: Option<usize>,
    pub reads: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Done,
    Asked,
    Stopped,
    Open,
    Unknown,
}

impl State {
    fn id(self) -> Option<&'static str> {
        match self {
            Self::Done => Some("done"),
            Self::Asked => Some("asked"),
            Self::Stopped => Some("stopped"),
            Self::Open => Some("open"),
            Self::Unknown => None,
        }
    }
}

pub struct Iteration {
    pub from: usize,
    pub to: usize,
    pub at: Option<i64>,
    pub end: Option<i64>,
    pub text: String,
    /// Who started it: `you`, `task` (a finished background task), `none`.
    pub by: &'static str,
    pub state: State,
    pub outcome: Option<String>,
}

pub struct Story {
    pub requests: Vec<Request>,
    pub splits: Vec<Split>,
    /// Requests that follow a compaction.
    pub cuts: Vec<usize>,
    pub iterations: Vec<Iteration>,
    pub calls: Vec<Call>,
    /// Whether the log ties a call to the request that sent it.
    pub linked: bool,
    pub price: Option<Price>,
    /// Whether this kind of log records tool calls at all.
    pub records_calls: bool,
    pub last_event: Option<i64>,
}

#[derive(Default)]
struct Mark {
    offset: i64,
    at: Option<i64>,
    end: Option<i64>,
    result_offset: Option<i64>,
    failed: Option<bool>,
}

struct Prompt {
    at: Option<i64>,
    by: &'static str,
    text: Option<String>,
}

struct CodexItem {
    offset: i64,
    after: Option<String>,
    id: String,
    tool: String,
    target: String,
    at: Option<i64>,
    took: Option<i64>,
    failed: Option<bool>,
    exit: Option<i64>,
    sent: Option<i64>,
    returned: Option<i64>,
}

/// Times and outcomes, which the token attribution does not keep.
#[derive(Default)]
struct Marks {
    calls: HashMap<String, Mark>,
    prompts: HashMap<i64, Prompt>,
    /// Assistant text by offset: a bounded preview and whether it asks.
    replies: Vec<(i64, String, bool)>,
    /// Turn ends by offset.
    ends: Vec<(i64, State)>,
    items: Vec<CodexItem>,
    price: Option<Price>,
    last_event: Option<i64>,
}

/// What Claude Code itself recorded about the cost at API prices, and the
/// input it counted for it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Price {
    pub usd: f64,
    pub input: i64,
    /// Totals of earlier runs, after which the client counted from zero.
    pub before: (f64, i64),
    pub incomplete: bool,
}

impl Price {
    /// Each record repeats the running totals; a smaller one starts again.
    fn add(&mut self, usd: f64, input: i64, incomplete: bool) {
        let running = self.input - self.before.1;
        if input < running {
            self.before = (self.usd, self.input);
        }
        self.usd = self.before.0 + usd;
        self.input = self.before.1 + input;
        self.incomplete |= incomplete;
    }

    /// The price belongs to a session only when it covers the same input.
    /// After `/clear` the client keeps counting, so a record can hold the
    /// work of another session; it can also miss a part of this one. Small
    /// helper requests that the log leaves out are allowed for.
    pub fn json(self, input: i64) -> Value {
        let ratio = self.input as f64 / input.max(1) as f64;
        let covers = if self.incomplete {
            "unknown"
        } else if ratio < 0.98 {
            "part"
        } else if ratio > 1.25 {
            "more"
        } else {
            "all"
        };
        json!({ "covers": covers, "usd": (covers == "all").then_some(self.usd) })
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CostState {
    #[serde(rename = "totalCostUSD")]
    usd: f64,
    #[serde(default)]
    has_unknown_model_cost: bool,
    #[serde(default)]
    model_usage: HashMap<String, CostUsage>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct CostUsage {
    input_tokens: i64,
    cache_read_input_tokens: i64,
    cache_creation_input_tokens: i64,
}

#[derive(Deserialize)]
struct Origin<'a> {
    #[serde(borrow)]
    origin: Option<OriginKind<'a>>,
}

#[derive(Deserialize)]
struct OriginKind<'a> {
    kind: Option<&'a str>,
}

#[derive(Deserialize)]
struct Reply<'a> {
    stop_reason: Option<&'a str>,
    #[serde(default)]
    content: Value,
}

fn preview(text: &str) -> Option<String> {
    let cut = text.floor_char_boundary(text.len().min(1_024));
    let words = text[..cut].split_whitespace().collect::<Vec<_>>().join(" ");
    (!words.is_empty()).then(|| crate::label(&words, 200))
}

fn asks(text: &str) -> bool {
    text.trim_end()
        .trim_end_matches(['*', '_', ')', '"'])
        .ends_with('?')
}

fn between<'a>(text: &'a str, open: &str, close: &str) -> Option<&'a str> {
    text.split_once(open)?
        .1
        .split_once(close)
        .map(|(inner, _)| inner)
}

/// Removes wrapper tags such as `<pasted_content id="…">` from a preview.
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('<') {
        let tail = &rest[start..];
        let tag = tail[1..]
            .chars()
            .next()
            .is_some_and(|c| c == '/' || c.is_ascii_lowercase());
        match tail.find('>').filter(|_| tag) {
            Some(end) => {
                out.push_str(&rest[..start]);
                rest = &tail[end + 1..];
            }
            None if tag => {
                out.push_str(&rest[..start]);
                rest = "";
            }
            None => {
                out.push_str(&rest[..=start]);
                rest = &rest[start + 1..];
            }
        }
    }
    out.push_str(rest);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

const INTERRUPTED: &str = "[Request interrupted by user";

fn marks(session: &Session) -> Result<Marks> {
    let mut marks = Marks::default();
    let mut last_call = None::<String>;
    let cwd = session.cwd.as_deref();
    let client = session.client;
    journal::scan(
        &session.path,
        session.stamp,
        0,
        session.offset,
        |offset, line| {
            if !matches!(client, Client::Claude | Client::Codex) {
                let Ok(record) = serde_json::from_slice::<Value>(line) else {
                    return Ok(());
                };
                let at = providers::record_time(client, &record);
                marks.last_event = marks.last_event.max(at);
                if providers::prompt(client, &record).is_some() {
                    marks.prompts.insert(
                        offset,
                        Prompt {
                            at,
                            by: "you",
                            text: None,
                        },
                    );
                }
                for event in providers::tool_events(client, &record) {
                    match event {
                        providers::ToolEvent::Call { id, .. } => {
                            marks.call(id, offset, at);
                        }
                        providers::ToolEvent::Result { id, failed, .. } => {
                            marks.result(id, offset, at, failed);
                        }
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
            let at = frame.time();
            for mark in detail::timing_marks(client, &frame) {
                match mark {
                    ToolMark::Call(id, _, _) => {
                        marks.call(id, offset, at);
                        last_call = Some(id.to_owned());
                    }
                    ToolMark::Result(id, failed) => {
                        // Codex reports a failed script only in its first line.
                        let failed = failed.or_else(|| {
                            (client == Client::Codex && find(line, b"\"Script failed").is_some())
                                .then_some(true)
                        });
                        // The Messages API leaves `is_error` out of a result
                        // that did not fail.
                        let failed = failed.or((client == Client::Claude).then_some(false));
                        marks.result(id, offset, at, failed);
                    }
                }
            }
            match (client, frame.kind) {
                (Client::Claude, "cost-state") => {
                    if let Ok(cost) = serde_json::from_slice::<CostState>(line) {
                        let input = cost
                            .model_usage
                            .values()
                            .map(|usage| {
                                usage.input_tokens
                                    + usage.cache_read_input_tokens
                                    + usage.cache_creation_input_tokens
                            })
                            .sum();
                        marks.price.get_or_insert_default().add(
                            cost.usd,
                            input,
                            cost.has_unknown_model_cost,
                        );
                    }
                }
                (Client::Claude, "assistant") => {
                    marks.last_event = marks.last_event.max(at);
                    if let Some(reply) = frame
                        .message
                        .and_then(|raw| serde_json::from_str::<Reply<'_>>(raw.get()).ok())
                    {
                        marks.reply(offset, &reply.content);
                        if reply.stop_reason == Some("end_turn") {
                            marks.ends.push((offset, State::Done));
                        }
                    }
                }
                (Client::Claude, "user") => {
                    marks.last_event = marks.last_event.max(at);
                    let kind = serde_json::from_slice::<Origin<'_>>(line)
                        .ok()
                        .and_then(|record| record.origin)
                        .and_then(|origin| origin.kind);
                    let text = frame
                        .message
                        .and_then(|raw| serde_json::from_str::<Value>(raw.get()).ok())
                        .and_then(|message| first_text(&message["content"]));
                    let Some(text) = text else {
                        return Ok(());
                    };
                    if text.starts_with(INTERRUPTED) {
                        marks.ends.push((offset, State::Stopped));
                        return Ok(());
                    }
                    let task = kind == Some("task-notification")
                        || text.trim_start().starts_with("<task-notification");
                    marks.prompts.insert(
                        offset,
                        Prompt {
                            at,
                            by: if task { "task" } else { "you" },
                            text: task
                                .then(|| {
                                    between(&text, "<summary>", "</summary>").and_then(preview)
                                })
                                .flatten(),
                        },
                    );
                }
                (Client::Codex, "response_item" | "event_msg") => {
                    marks.last_event = marks.last_event.max(at);
                    let Some(payload) = frame.payload.map(|raw| raw.get()) else {
                        return Ok(());
                    };
                    let bytes = payload.as_bytes();
                    if find(bytes, b"\"user_message\"").is_some()
                        || find(bytes, b"\"user\"").is_some()
                    {
                        marks.prompts.insert(
                            offset,
                            Prompt {
                                at,
                                by: "you",
                                text: None,
                            },
                        );
                    }
                    if find(bytes, b"\"turn_aborted\"").is_some() {
                        marks.ends.push((offset, State::Stopped));
                    } else if find(bytes, b"\"task_complete\"").is_some() {
                        marks.ends.push((offset, State::Done));
                    } else if find(bytes, b"\"agent_message\"").is_some() {
                        if let Ok(message) = serde_json::from_str::<Value>(payload)
                            && message["type"] == "agent_message"
                        {
                            marks.reply(offset, &message["message"]);
                        }
                    } else if find(bytes, b"\"item_completed\"").is_some()
                        && let Ok(event) = serde_json::from_str::<Value>(payload)
                        && event["type"] == "item_completed"
                        && let Some(mut item) = codex_item(&event, cwd)
                    {
                        item.offset = offset;
                        item.at = item.at.or(at);
                        item.after = last_call.clone();
                        marks.items.push(item);
                    }
                }
                _ => {}
            }
            Ok(())
        },
    )?;
    Ok(marks)
}

fn first_text(content: &Value) -> Option<String> {
    match content {
        Value::String(text) => Some(text.clone()),
        Value::Array(blocks) => {
            if blocks.iter().any(|block| block["type"] == "tool_result") {
                return None;
            }
            blocks
                .iter()
                .find_map(|block| block["text"].as_str())
                .map(str::to_owned)
                .or_else(|| (!blocks.is_empty()).then(String::new))
        }
        _ => None,
    }
}

impl Marks {
    fn call(&mut self, id: &str, offset: i64, at: Option<i64>) {
        self.calls.entry(id.to_owned()).or_insert(Mark {
            offset,
            at,
            ..Mark::default()
        });
    }

    fn result(&mut self, id: &str, offset: i64, at: Option<i64>, failed: Option<bool>) {
        if let Some(mark) = self.calls.get_mut(id)
            && mark.result_offset.is_none()
        {
            mark.result_offset = Some(offset);
            mark.end = at;
            mark.failed = failed;
        }
    }

    fn reply(&mut self, offset: i64, content: &Value) {
        let text = match content {
            Value::String(text) => Some(text.as_str()),
            Value::Array(blocks) => blocks
                .iter()
                .rev()
                .find(|block| block["type"] == "text")
                .and_then(|block| block["text"].as_str()),
            _ => None,
        };
        if let Some(text) = text
            && let Some(short) = preview(text)
        {
            self.replies.push((offset, short, asks(text)));
        }
    }
}

/// A command, connector call or file change that a Codex script ran.
fn codex_item(event: &Value, cwd: Option<&str>) -> Option<CodexItem> {
    let item = &event["item"];
    let bpe = o200k_base_singleton();
    let size = |value: &Value| match value {
        Value::Null => None,
        Value::String(text) => Some(estimate_text(text, bpe)),
        other => Some(estimate_text(&other.to_string(), bpe)),
    };
    let (tool, target, sent, returned) = match item["type"].as_str()? {
        "CommandExecution" => {
            let command = item["command"]
                .as_array()
                .and_then(|argv| argv.last())
                .unwrap_or(&item["command"]);
            let label = detail::describe_call("Shell", &json!({ "command": command }), cwd);
            (
                "exec_command".to_owned(),
                target("Shell", &label, SHELL),
                size(command),
                size(&item["aggregated_output"]),
            )
        }
        "McpToolCall" => {
            let (server, name) = (item["server"].as_str()?, item["tool"].as_str()?);
            let app = item["appName"].as_str().unwrap_or(server);
            (
                format!("mcp__{server}__{name}"),
                crate::label(&format!("{app} · {name}"), 120),
                size(&item["arguments"]),
                size(&item["result"]),
            )
        }
        "FileChange" => {
            let files: Vec<&str> = item["changes"]
                .as_object()
                .map_or_else(Vec::new, |changes| {
                    changes
                        .keys()
                        .filter_map(|path| Path::new(path).file_name()?.to_str())
                        .collect()
                });
            let target = match files.as_slice() {
                [] => "Edit files".to_owned(),
                [only] => format!("Edit {only}"),
                [first, rest @ ..] => format!("Edit {first} and {} more", rest.len()),
            };
            (
                "apply_patch".to_owned(),
                crate::label(&target, 120),
                size(&item["changes"]),
                size(&item["stdout"]),
            )
        }
        "ImageView" => ("view_image".to_owned(), "View image".to_owned(), None, None),
        "Extension" if !item["query"].is_null() => (
            "web_search".to_owned(),
            "Web search".to_owned(),
            size(&item["query"]),
            size(&item["results"]),
        ),
        _ => return None,
    };
    let exit = item["exit_code"].as_i64();
    let failed = match (item["status"].as_str(), exit) {
        (Some("failed" | "declined"), _) => Some(true),
        (_, Some(code)) => Some(code != 0),
        (Some("completed"), None) => Some(false),
        _ => None,
    };
    let end = event["completed_at_ms"].as_i64().filter(|&at| at > 0);
    let start = event["started_at_ms"].as_i64().filter(|&at| at > 0);
    let measured = item["duration"]["secs"]
        .as_i64()
        .map(|secs| secs * 1_000 + item["duration"]["nanos"].as_i64().unwrap_or(0) / 1_000_000);
    Some(CodexItem {
        offset: 0,
        after: None,
        id: item["id"].as_str().unwrap_or_default().to_owned(),
        tool,
        target,
        at: start.or(end),
        took: measured.or_else(|| Some(end? - start?).filter(|&ms| ms >= 0)),
        failed,
        exit,
        sent,
        returned,
    })
}

pub struct Parts<'a> {
    pub snapshot: Option<&'a Snapshot>,
    pub attribution: Option<&'a Attribution>,
    pub ordered: &'a Ordered,
    /// Estimated instructions at the start of a Codex thread.
    pub startup: Option<i64>,
}

impl Story {
    pub fn build(
        session: &Session,
        requests: Vec<Request>,
        compactions: &[i64],
        parts: &Parts<'_>,
    ) -> Result<Self> {
        let marks = marks(session)?;
        let cuts = cuts(&requests, compactions);
        let splits = splits(&requests, &cuts, parts);
        let (calls, linked) = calls(&requests, &cuts, parts, &marks);
        let iterations = iterations(&requests, parts, &marks);
        Ok(Self {
            requests,
            splits,
            cuts,
            iterations,
            calls,
            linked,
            price: marks.price,
            records_calls: parts.attribution.is_some() && session.client != Client::Gemini,
            last_event: marks.last_event,
        })
    }

    pub fn json(&self) -> Value {
        json!({
            "classes": CLASS_IDS,
            "linked": self.linked,
            "recordsCalls": self.records_calls,
            "lastEvent": self.last_event,
            "idleGapMs": IDLE_GAP_MS,
            "cuts": self.cuts,
            // [time, input, cached, output, split by class]
            "requests": self.requests.iter().zip(&self.splits).map(|(request, split)| json!([
                request.at, request.usage.input, request.usage.cached, request.usage.output, split,
            ])).collect::<Vec<_>>(),
            "iterations": self.iterations.iter().map(|iteration| json!({
                "from": iteration.from, "to": iteration.to, "at": iteration.at, "end": iteration.end,
                "text": mask(&iteration.text).0, "by": iteration.by, "state": iteration.state.id(),
                "outcome": iteration.outcome.as_deref().map(|text| mask(text).0),
            })).collect::<Vec<_>>(),
            "calls": self.calls.iter().map(|call| json!({
                "key": call.key, "at": call.at, "took": call.took, "failed": call.failed,
                "exit": call.exit, "to": CLASS_IDS[call.to], "target": mask(&call.target).0,
                "request": call.request, "sent": call.sent, "returned": call.returned,
                "in": call.first_read, "reads": call.reads,
            })).collect::<Vec<_>>(),
        })
    }
}

/// Requests that directly follow at least one compaction.
pub fn cuts(requests: &[Request], compactions: &[i64]) -> Vec<usize> {
    let mut cuts: Vec<usize> = compactions
        .iter()
        .map(|marker| requests.partition_point(|request| request.offset <= *marker))
        .filter(|&next| next > 0 && next < requests.len())
        .collect();
    cuts.dedup();
    cuts
}

fn splits(requests: &[Request], cuts: &[usize], parts: &Parts<'_>) -> Vec<Split> {
    let measured = parts.snapshot.map(|snapshot| snapshot.split_by(class));
    let ordered = parts.ordered.split_by(class);
    let first_model = requests
        .first()
        .and_then(|request| request.model.as_deref());
    let mut same_model = true;
    let mut out = Vec::with_capacity(requests.len());
    for (i, request) in requests.iter().enumerate() {
        same_model &= request.model.as_deref() == first_model;
        let mut split = measured
            .as_ref()
            .and_then(|measured| measured[i])
            .unwrap_or(ordered[i]);
        let shape = parts
            .snapshot
            .and_then(|snapshot| Some(&snapshot.shapes[snapshot.shape_of[i]?]));
        split[START] += match shape {
            Some(groups) => groups.iter().map(|group| group.total()).sum(),
            None if same_model && cuts.first().is_none_or(|&cut| i < cut) => {
                parts.startup.unwrap_or(0)
            }
            None => 0,
        };
        out.push(fit(split, request.usage.input));
    }
    out
}

fn calls(
    requests: &[Request],
    cuts: &[usize],
    parts: &Parts<'_>,
    marks: &Marks,
) -> (Vec<Call>, bool) {
    let Some(attribution) = parts.attribution else {
        return (Vec::new(), false);
    };
    let receipts = parts.snapshot.map(Snapshot::receipts);
    let items = !marks.items.is_empty();
    let mut calls = Vec::new();
    let mut sent_by = HashMap::new();
    for (request, issued) in attribution.calls_by_request.iter().enumerate() {
        for call in issued {
            sent_by.insert(call.id.as_str(), request);
            let mark = marks.calls.get(&call.id);
            let failed = mark.and_then(|mark| mark.failed);
            let tool = call.tool.name();
            // With recorded items, a script is only the wrapper around them.
            if items && matches!(tool, "exec" | "wait") && failed != Some(true) {
                continue;
            }
            let observed = receipts
                .as_ref()
                .and_then(|receipts| receipts.get(call.id.as_str()).copied());
            let (first_read, _, _) = result_route(request, call.result, observed, parts.snapshot);
            let end = first_read.map(|first| {
                cuts.iter()
                    .find(|&&cut| cut > first)
                    .copied()
                    .unwrap_or(requests.len())
            });
            let to = labelled_destination(tool, &call.tool.description);
            calls.push(Call {
                key: digest(&call.id),
                // Antigravity numbers its calls inside the request record.
                offset: mark.map_or(requests[request].offset, |mark| mark.offset),
                result: mark.and_then(|mark| mark.result_offset),
                id: call.id.clone(),
                at: mark.and_then(|mark| mark.at).or(requests[request].at),
                took: mark.and_then(|mark| Some(mark.end? - mark.at?).filter(|&ms| ms >= 0)),
                failed,
                exit: None,
                to,
                target: target(tool, &call.tool.description, to),
                request,
                sent: call.argument_tokens,
                returned: call.estimate,
                first_read,
                reads: first_read.zip(end).map_or(0, |(first, end)| end - first),
            });
        }
    }
    let last = requests.len().saturating_sub(1);
    let mut seen = HashSet::new();
    for item in &marks.items {
        if requests.is_empty() || !seen.insert((item.id.as_str(), item.offset)) {
            continue;
        }
        let request = item
            .after
            .as_deref()
            .and_then(|id| sent_by.get(id).copied())
            .unwrap_or_else(|| {
                requests
                    .partition_point(|r| r.offset <= item.offset)
                    .min(last)
            });
        calls.push(Call {
            key: digest(&format!("{}:{}", item.id, item.offset)),
            id: item.id.clone(),
            offset: item.offset,
            result: Some(item.offset),
            at: item.at,
            took: item.took,
            failed: item.failed,
            exit: item.exit,
            to: destination(&item.tool),
            target: item.target.clone(),
            request,
            sent: item.sent,
            returned: item.returned,
            first_read: None,
            reads: 0,
        });
    }
    calls.sort_by_key(|call| (call.request, call.at, call.offset));
    (calls, !items)
}

fn iterations(requests: &[Request], parts: &Parts<'_>, marks: &Marks) -> Vec<Iteration> {
    if requests.is_empty() {
        return Vec::new();
    }
    let followups: HashSet<i64> = parts.ordered.followups.iter().map(|(at, _)| *at).collect();
    let mut starts: Vec<(i64, String)> = Vec::new();
    for prompt in parts.attribution.into_iter().flat_map(|a| &a.prompts) {
        let text = prompt.preview.trim_start();
        if followups.contains(&prompt.offset)
            || text.starts_with(INTERRUPTED)
            || text.starts_with("<bash-")
        {
            continue;
        }
        let mark = marks.prompts.get(&prompt.offset);
        let shown = mark
            .and_then(|mark| mark.text.clone())
            .unwrap_or_else(|| plain(text));
        starts.push((prompt.offset, shown));
    }
    // A prompt that no request answered belongs to the one that was answered.
    let mut spans: Vec<(usize, Option<usize>)> = Vec::new();
    for (i, (offset, _)) in starts.iter().enumerate() {
        let from = requests.partition_point(|request| request.offset <= *offset);
        if from >= requests.len() {
            continue;
        }
        if spans.last().is_some_and(|(last, _)| *last == from) {
            spans.pop();
        }
        spans.push((from, Some(i)));
    }
    if spans.first().is_none_or(|(from, _)| *from > 0) {
        spans.insert(0, (0, None));
    }
    let mut out = Vec::with_capacity(spans.len());
    for (n, &(from, prompt)) in spans.iter().enumerate() {
        let next = spans.get(n + 1);
        let to = next.map_or(requests.len(), |(next, _)| *next) - 1;
        let offset = prompt.map_or(0, |i| starts[i].0);
        let until = next
            .and_then(|(_, prompt)| prompt.map(|i| starts[i].0))
            .unwrap_or(i64::MAX);
        let within = |at: i64| at >= offset && at < until;
        let mark = marks.prompts.get(&offset).filter(|_| prompt.is_some());
        let reply = marks.replies.iter().rev().find(|(at, _, _)| within(*at));
        let state = match marks.ends.iter().rev().find(|(at, _)| within(*at)) {
            Some((_, State::Done)) if reply.is_some_and(|(_, _, asks)| *asks) => State::Asked,
            Some((_, state)) => *state,
            None if marks.ends.is_empty() && marks.replies.is_empty() => State::Unknown,
            None if next.is_none() => State::Open,
            None => State::Unknown,
        };
        let requests = &requests[from..=to];
        out.push(Iteration {
            from,
            to,
            at: mark
                .and_then(|mark| mark.at)
                .or_else(|| requests.iter().find_map(|request| request.at)),
            end: requests.iter().filter_map(|request| request.at).max(),
            text: prompt.map_or_else(String::new, |i| starts[i].1.clone()),
            by: match (prompt, mark) {
                (None, _) => "none",
                (_, Some(mark)) => mark.by,
                _ => "you",
            },
            state,
            outcome: reply.map(|(_, text, _)| text.clone()),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_price_counts_once_and_only_for_the_same_input() {
        let mut price = Price::default();
        price.add(1.0, 100, false);
        price.add(1.0, 100, false);
        price.add(3.0, 250, false);
        // The client started from zero.
        price.add(0.5, 50, false);
        price.add(1.0, 90, false);
        assert_eq!((price.usd, price.input), (4.0, 340));
        assert_eq!(price.json(340), json!({"covers":"all","usd":4.0}));
        assert_eq!(price.json(500), json!({"covers":"part","usd":null}));
        assert_eq!(price.json(100), json!({"covers":"more","usd":null}));
        price.add(2.0, 100, true);
        assert_eq!(price.json(350)["covers"], "unknown");
    }
}
