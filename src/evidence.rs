use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Write;
use std::path::PathBuf;

use anyhow::{Context, Result};
use memchr::memmem;
use serde::Deserialize;
use serde_json::{Value, value::RawValue};
use sha2::{Digest, Sha256};
use tiktoken_rs::o200k_base_singleton;

use crate::detail::{self, Attachments, ContentMeasure, estimate_text};
use crate::index::{Request, Session};
use crate::journal::{self, Client, FileStamp, Frame, providers};
use crate::messages::{self, Kind};
use crate::{grouped, label, signed};

#[derive(Clone, PartialEq, Eq)]
pub struct Query {
    pub index: usize,
    client: Client,
    session: String,
    path: PathBuf,
    stamp: FileStamp,
    previous: i64,
    current: i64,
    end: i64,
    delta: i64,
    boundary: Option<&'static str>,
}

pub enum Row {
    Fact(&'static str, String),
    Note(&'static str),
}

pub enum Boundary {
    Source,
    AggregatedUsage,
}

pub struct Report {
    pub rows: Vec<Row>,
    pub show_linked_balance: bool,
    pub boundary: Option<Boundary>,
}

impl Report {
    pub fn unavailable(reason: &'static str) -> Self {
        Self {
            rows: vec![Row::Note(reason)],
            show_linked_balance: true,
            boundary: None,
        }
    }

    fn boundary(reason: &'static str) -> Self {
        Self {
            rows: vec![Row::Note(reason)],
            show_linked_balance: false,
            boundary: Some(Boundary::Source),
        }
    }
}

impl Query {
    pub fn new(
        session: &Session,
        requests: &[Request],
        compactions: &[i64],
        index: usize,
    ) -> Option<Self> {
        let previous = requests.get(index.checked_sub(1)?)?;
        let current = requests.get(index)?;
        let change = detail::request_change(Some(previous), current, None, compactions);
        let boundary = match (change.compacted, change.model_changed) {
            (true, true) => {
                Some("The model changed and the context compacted between these requests.")
            }
            (true, false) => Some("The context compacted between these requests."),
            (false, true) => Some("The model changed between these requests."),
            (false, false) => None,
        };
        Some(Self {
            index,
            client: session.client,
            session: session.native_id().to_owned(),
            path: session.path.clone(),
            stamp: session.stamp,
            previous: previous.offset,
            current: current.offset,
            end: requests
                .get(index + 1)
                .map_or(session.offset, |next| next.offset),
            delta: current.usage.input - previous.usage.input,
            boundary,
        })
    }

    pub fn inspect(&self) -> Report {
        if let Some(reason) = self.boundary {
            return Report::boundary(reason);
        }
        match self.client {
            Client::Claude => claude(self, true),
            Client::Codex => codex(self),
            Client::Qwen | Client::Kimi | Client::Antigravity => provider_inputs(self),
            Client::Gemini => Ok(Report::unavailable(
                "Gemini CLI input attribution is unavailable.",
            )),
        }
        .unwrap_or_else(|_| Report::unavailable("The selected journal range could not be read."))
    }

    pub fn comparison_boundary(&self) -> Option<Boundary> {
        if self.boundary.is_some() {
            return Some(Boundary::Source);
        }
        (self.client == Client::Claude)
            .then(|| claude(self, false).ok()?.boundary)
            .flatten()
    }
}

pub fn show(
    out: &mut dyn Write,
    session: &Session,
    requests: &[Request],
    compactions: &[i64],
    number: usize,
) -> Result<()> {
    let index = number - 1;
    let request = requests.get(index).with_context(|| {
        format!(
            "request #{number} was not found ({} recorded)",
            requests.len()
        )
    })?;
    writeln!(
        out,
        "{}  {}  {} · Request #{number}",
        session.client.name(),
        label(session.project(), 50),
        label(&session.key, 80),
    )?;
    writeln!(out, "Reported input  {}", grouped(request.usage.input))?;
    let Some(query) = Query::new(session, requests, compactions, index) else {
        writeln!(
            out,
            "This is the first recorded request. Select a later request to compare inputs."
        )?;
        return Ok(());
    };
    writeln!(
        out,
        "Input change    {} from #{}",
        signed(query.delta),
        index
    )?;
    let report = query.inspect();
    for row in report.rows {
        match row {
            Row::Fact(name, value) => writeln!(out, "{name:<27}  {value}")?,
            Row::Note(note) => writeln!(out, "{note}")?,
        }
    }
    let Ok(actions) = detail::collect(session, requests, compactions) else {
        writeln!(out, "Journal actions are unavailable.")?;
        return Ok(());
    };
    let linked = &actions.by_request[index];
    if report.show_linked_balance {
        let change = detail::request_change(
            Some(&requests[index - 1]),
            request,
            Some(linked),
            compactions,
        );
        if let Some(remaining) = change.unattributed {
            let tools = change
                .tool_tokens
                .map_or_else(|| "—".into(), |tokens| format!("~{}", grouped(tokens)));
            writeln!(out, "{:<27}  {tools}", "Linked tool text")?;
            writeln!(out, "{:<27}  ~{}", "After linked text", signed(remaining))?;
        }
    }
    if !linked.is_empty() {
        writeln!(out, "\nLinked results · estimated text tokens")?;
        for output in linked {
            write!(out, "  {}  ", output.route(number))?;
            detail::write_output(out, output)?;
        }
    }
    let called = detail::call_summary(&actions.calls_by_request[index]);
    if !called.is_empty() {
        writeln!(out, "Calls issued by #{number}  {called}")?;
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClaudeRecord<'a> {
    #[serde(rename = "type")]
    kind: &'a str,
    #[serde(default)]
    is_sidechain: bool,
    session_id: Option<&'a str>,
    agent_id: Option<&'a str>,
    query_source: Option<&'a str>,
    request_ref: Option<&'a str>,
    id: Option<&'a str>,
    base: Option<&'a str>,
    keep: Option<usize>,
    #[serde(borrow)]
    tail: Option<Vec<&'a str>>,
    hash: Option<&'a str>,
    shape_hash: Option<&'a str>,
    #[serde(borrow)]
    shape: Option<&'a RawValue>,
    #[serde(borrow)]
    message: Option<&'a RawValue>,
}

#[derive(PartialEq, Eq)]
struct Delta {
    agent: Option<String>,
    source: Option<String>,
    base: Option<String>,
    keep: usize,
    tail: Vec<String>,
    shape: Option<String>,
}

struct Recorded<T> {
    offset: i64,
    end: i64,
    data: Option<T>,
}

fn remember<T: Eq>(
    records: &mut HashMap<String, Recorded<T>>,
    key: &str,
    offset: i64,
    len: usize,
    data: T,
) {
    match records.get_mut(key) {
        Some(record) if record.data.as_ref() != Some(&data) => record.data = None,
        Some(_) => {}
        None => {
            records.insert(
                key.to_owned(),
                Recorded {
                    offset,
                    end: offset + len as i64,
                    data: Some(data),
                },
            );
        }
    }
}

fn checked_body(
    query: &Query,
    records: &HashMap<String, Recorded<[u8; 32]>>,
    hash: &str,
    limit: i64,
) -> Result<Option<Value>> {
    let Some(record) = records.get(hash).filter(|record| record.offset < limit) else {
        return Ok(None);
    };
    if record.data.is_none() {
        return Ok(None);
    }
    let mut body = None;
    journal::scan(
        &query.path,
        query.stamp,
        record.offset,
        record.end,
        |_, line| {
            let Ok(saved) = serde_json::from_slice::<ClaudeRecord<'_>>(line) else {
                return Ok(());
            };
            let raw = match saved.kind {
                "api-request-blob" if saved.hash == Some(hash) => saved.message,
                "api-request-shape" if saved.shape_hash == Some(hash) => saved.shape,
                _ => None,
            };
            if !saved.is_sidechain
                && saved.session_id.is_none_or(|id| id == query.session)
                && let Some(raw) = raw
                && let Ok(value @ Value::Object(_)) = serde_json::from_str::<Value>(raw.get())
            {
                // Match the observed format. Other hash encodings remain unavailable.
                let digest = Sha256::digest(serde_json::to_vec(&value)?);
                if hash == format!("{digest:x}") {
                    body = Some(value);
                }
            }
            Ok(())
        },
    )?;
    Ok(body)
}

struct Anchor {
    offset: i64,
    id: String,
    agent: Option<String>,
}

struct Snapshot<'a> {
    offset: i64,
    source: Option<&'a str>,
    shape: Option<&'a str>,
    messages: Vec<&'a str>,
}

fn snapshot<'a>(
    requests: &'a HashMap<String, Recorded<Delta>>,
    anchor: &Anchor,
) -> Option<Snapshot<'a>> {
    let mut chain = Vec::new();
    let mut next = Some(anchor.id.as_str());
    let mut limit = anchor.offset;
    while let Some(id) = next {
        let recorded = requests.get(id)?;
        let delta = recorded.data.as_ref()?;
        if recorded.offset >= limit || delta.agent != anchor.agent {
            return None;
        }
        limit = recorded.offset;
        next = delta.base.as_deref();
        chain.push(delta);
    }
    let current = chain.first()?;
    let mut messages = Vec::new();
    for delta in chain.iter().rev() {
        if delta.keep > messages.len() {
            return None;
        }
        messages.truncate(delta.keep);
        messages.extend(delta.tail.iter().map(String::as_str));
    }
    Some(Snapshot {
        offset: requests[&anchor.id].offset,
        source: current.source.as_deref(),
        shape: current.shape.as_deref(),
        messages,
    })
}

fn claude(query: &Query, include_details: bool) -> Result<Report> {
    let mut anchors = [None, None];
    let mut iteration_inputs = [None, None];
    let mut requests = HashMap::new();
    let mut blobs = HashMap::new();
    let mut shapes = HashMap::new();
    let saved_request = memmem::Finder::new(if include_details {
        b"\"api-request".as_slice()
    } else {
        b"\"api-request\""
    });
    journal::scan(&query.path, query.stamp, 0, query.end, |offset, line| {
        let anchor = [query.previous, query.current]
            .iter()
            .position(|&at| offset == at);
        if offset > query.current || (anchor.is_none() && saved_request.find(line).is_none()) {
            return Ok(());
        }
        let Ok(record) = serde_json::from_slice::<ClaudeRecord<'_>>(line) else {
            return Ok(());
        };
        if record.is_sidechain || record.session_id.is_some_and(|id| id != query.session) {
            return Ok(());
        }
        match record.kind {
            "assistant" => {
                if let Some(index) = anchor {
                    iteration_inputs[index] = record
                        .message
                        .and_then(journal::claude_message_iteration_inputs);
                }
                if let (Some(index), Some(id)) = (anchor, record.request_ref) {
                    anchors[index] = Some(Anchor {
                        offset,
                        id: id.to_owned(),
                        agent: record.agent_id.map(str::to_owned),
                    });
                }
            }
            "api-request" => {
                if let (Some(id), Some(keep), Some(tail)) = (record.id, record.keep, record.tail) {
                    remember(
                        &mut requests,
                        id,
                        offset,
                        line.len(),
                        Delta {
                            agent: record.agent_id.map(str::to_owned),
                            source: record.query_source.map(str::to_owned),
                            base: record.base.map(str::to_owned),
                            keep,
                            tail: tail.into_iter().map(str::to_owned).collect(),
                            shape: record.shape_hash.map(str::to_owned),
                        },
                    );
                }
            }
            "api-request-blob" if include_details => {
                if let (Some(hash), Some(body)) = (record.hash, record.message)
                    && body.get().starts_with('{')
                {
                    let digest: [u8; 32] = Sha256::digest(body.get()).into();
                    remember(&mut blobs, hash, offset, line.len(), digest);
                }
            }
            "api-request-shape" if include_details => {
                if let (Some(hash), Some(body)) = (record.shape_hash, record.shape)
                    && body.get().starts_with('{')
                {
                    let digest: [u8; 32] = Sha256::digest(body.get()).into();
                    remember(&mut shapes, hash, offset, line.len(), digest);
                }
            }
            _ => {}
        }
        Ok(())
    })?;
    if iteration_inputs.iter().any(Option::is_some) {
        let mut rows = vec![Row::Note(
            "Claude summed multiple message iterations in a reported input. This pair cannot measure context growth.",
        )];
        for (label, inputs) in ["Previous iteration inputs", "Current iteration inputs"]
            .into_iter()
            .zip(iteration_inputs)
        {
            if let Some(inputs) = inputs {
                let values = inputs
                    .into_iter()
                    .map(grouped)
                    .collect::<Vec<_>>()
                    .join(" + ");
                rows.push(Row::Fact(label, values));
            }
        }
        return Ok(Report {
            rows,
            show_linked_balance: false,
            boundary: Some(Boundary::AggregatedUsage),
        });
    }
    let [Some(before), Some(after)] = anchors else {
        return Ok(Report::unavailable(
            "Claude request references are unavailable for this pair.",
        ));
    };
    if before.agent != after.agent || before.id == after.id {
        return Ok(Report::boundary(
            "These samples lack two distinct requests in the same Claude agent.",
        ));
    }
    let (Some(before), Some(after)) = (snapshot(&requests, &before), snapshot(&requests, &after))
    else {
        return Ok(Report::unavailable(
            "Claude saved an incomplete request history for this pair.",
        ));
    };
    if before.offset >= after.offset {
        return Ok(Report::boundary(
            "Claude saved these request snapshots out of order.",
        ));
    }
    if before
        .source
        .zip(after.source)
        .is_some_and(|(old, new)| old != new)
    {
        return Ok(Report::boundary(
            "Claude request source changed between these samples.",
        ));
    }
    if !include_details {
        return Ok(Report {
            rows: Vec::new(),
            show_linked_balance: true,
            boundary: None,
        });
    }
    let shape = match before.shape.zip(after.shape) {
        Some((old, new)) if checked_body(query, &shapes, old, before.offset)?.is_some() => {
            if old == new {
                "Same recorded shape"
            } else if checked_body(query, &shapes, new, after.offset)?.is_some() {
                "Changed · size unavailable"
            } else {
                "Recorded shape unavailable"
            }
        }
        _ => "Recorded shape unavailable",
    };
    let mut rows = vec![
        Row::Fact("Source", "Claude request snapshots".into()),
        Row::Fact("System and tool definitions", shape.into()),
    ];
    let mut changes = HashMap::<&str, i64>::new();
    for hash in &before.messages {
        *changes.entry(hash).or_default() -= 1;
    }
    for hash in &after.messages {
        *changes.entry(hash).or_default() += 1;
    }
    let added = changes.values().filter(|&&count| count > 0).sum::<i64>();
    let removed = changes
        .values()
        .filter(|&&count| count < 0)
        .sum::<i64>()
        .abs();
    let mut stats = Counts::default();
    let mut missing = 0;
    for (hash, count) in changes.into_iter().filter(|&(_, count)| count != 0) {
        let latest = if count > 0 {
            after.offset
        } else {
            before.offset
        };
        if !checked_body(query, &blobs, hash, latest)?
            .is_some_and(|body| stats.claude_message(&body, count))
        {
            missing += count.abs();
        }
    }
    rows.push(Row::Fact(
        "Messages",
        format!(
            "{} → {} · {} added · {} removed",
            before.messages.len(),
            after.messages.len(),
            added,
            removed
        ),
    ));
    if before.messages != after.messages && added == 0 && removed == 0 {
        rows.push(Row::Note("Recorded message order changed."));
    }
    if missing > 0 {
        rows.push(Row::Fact("Changed messages missing", grouped(missing)));
    }
    stats.append_rows(&mut rows, true);
    let has_visible_delta = !stats.tokens.is_empty();
    if has_visible_delta {
        let visible = stats.tokens.values().sum::<i64>();
        rows.push(Row::Fact(
            "Remaining change",
            format!("~{}", signed(query.delta - visible)),
        ));
    }
    rows.push(Row::Note(
        "Token estimates cover visible text and call arguments.",
    ));
    Ok(Report {
        rows,
        show_linked_balance: !has_visible_delta,
        boundary: None,
    })
}

#[derive(Default)]
struct Counts {
    tokens: BTreeMap<&'static str, i64>,
    added_attachments: Attachments,
    removed_attachments: Attachments,
    added_thinking: i64,
    removed_thinking: i64,
    opaque: i64,
}

impl Counts {
    fn append_rows(&self, rows: &mut Vec<Row>, net: bool) {
        for (&name, &tokens) in &self.tokens {
            let count = if net { signed(tokens) } else { grouped(tokens) };
            rows.push(Row::Fact(name, format!("~{count}")));
        }
        if let Some(summary) = self.added_attachments.summary() {
            let title = if net {
                "Attachments added"
            } else {
                "Journal attachments"
            };
            rows.push(Row::Fact(
                title,
                format!("{summary} · token counts unavailable"),
            ));
        }
        if let Some(summary) = self.removed_attachments.summary() {
            rows.push(Row::Fact(
                "Attachments removed",
                format!("{summary} · token counts unavailable"),
            ));
        }
        if self.added_thinking > 0 || self.removed_thinking > 0 {
            rows.push(Row::Fact(
                "Thinking blocks",
                format!(
                    "{} added · {} removed",
                    grouped(self.added_thinking),
                    grouped(self.removed_thinking),
                ),
            ));
        }
        if self.opaque > 0 {
            rows.push(Row::Fact("Opaque or partial blocks", grouped(self.opaque)));
        }
    }

    fn add(&mut self, name: &'static str, count: i64, content: Option<&Value>) {
        let measure = ContentMeasure::inspect(content);
        if measure.tokens > 0 || measure.complete() {
            *self.tokens.entry(name).or_default() += count * measure.tokens;
        }
        let attachments = if count > 0 {
            &mut self.added_attachments
        } else {
            &mut self.removed_attachments
        };
        attachments.merge(&measure.attachments, count.abs());
        if measure.missing_text {
            self.opaque += count.abs();
        }
    }

    fn claude_message(&mut self, value: &Value, count: i64) -> bool {
        let name = match value["role"].as_str() {
            Some("assistant") => "Assistant text",
            Some("user") => "User-role text",
            Some("system" | "developer") => "Instruction-role text",
            _ => return false,
        };
        match value.get("content") {
            Some(content @ Value::String(_)) => self.add(name, count, Some(content)),
            Some(Value::Array(blocks)) => {
                for block in blocks {
                    match block["type"].as_str() {
                        Some("text") => self.add(name, count, block.get("text")),
                        Some("tool_result") => {
                            self.add("Tool results", count, block.get("content"))
                        }
                        Some("tool_use") => {
                            if let (Some(name), Some(input)) =
                                (block["name"].as_str(), block.get("input"))
                            {
                                let bpe = o200k_base_singleton();
                                let tokens = estimate_text(name, bpe)
                                    + estimate_text(&input.to_string(), bpe);
                                *self.tokens.entry("Tool calls").or_default() += count * tokens;
                            } else {
                                self.opaque += count.abs();
                            }
                        }
                        Some("thinking" | "redacted_thinking") => {
                            if count > 0 {
                                self.added_thinking += count;
                            } else {
                                self.removed_thinking -= count;
                            }
                        }
                        Some("image" | "document") => self.add(name, count, Some(block)),
                        _ => self.opaque += count.abs(),
                    }
                }
            }
            _ => return false,
        }
        true
    }
}

fn codex(query: &Query) -> Result<Report> {
    let mut stats = Counts::default();
    let mut seen = HashSet::new();
    let metadata = memmem::Finder::new(b"\"content_item_metadata\"");
    journal::scan(
        &query.path,
        query.stamp,
        query.previous,
        query.current,
        |offset, line| {
            if offset == query.previous || metadata.find(line).is_none() {
                return Ok(());
            }
            if let Ok(frame) = Frame::read(line)
                && frame.kind == "response_item"
                && !frame.sidechain
                && let Some(payload) = frame.payload
                && let Ok(message) = serde_json::from_str::<Value>(payload.get())
                && matches!(message["role"].as_str(), Some("user" | "developer"))
                && let Some(blocks) = journal::codex_message_blocks(&message)
                && message["id"]
                    .as_str()
                    .is_none_or(|id| seen.insert(id.to_owned()))
            {
                for (block, provenance) in blocks {
                    let source = match provenance {
                        Some("agents_md") => "Workspace instructions",
                        Some("harness") => "Harness context",
                        Some("skills") => "Skill context",
                        Some("tool") => "Tool instructions",
                        Some("user") => "User input",
                        _ => continue,
                    };
                    stats.add(source, 1, Some(block));
                }
            }
            Ok(())
        },
    )?;
    let mut rows = vec![Row::Fact("Source", "Codex journal provenance".into())];
    stats.append_rows(&mut rows, false);
    if rows.len() == 1 {
        return Ok(Report::unavailable(
            "No typed input records are available between these usage samples.",
        ));
    }
    rows.push(Row::Note(
        "Estimates cover typed entries between samples. Exact request membership is unavailable.",
    ));
    Ok(Report {
        rows,
        show_linked_balance: true,
        boundary: None,
    })
}

fn provider_inputs(query: &Query) -> Result<Report> {
    let markers: &[&[u8]] = if query.client == Client::Antigravity {
        journal::antigravity::CONTEXT_RECORDS
    } else if query.client == Client::Qwen {
        &[b"\"user\""]
    } else {
        &[b"\"context.append_message\""]
    };
    let mut counts = BTreeMap::new();
    let mut attachments = 0;
    journal::scan(
        &query.path,
        query.stamp,
        query.previous,
        query.current,
        |_, line| {
            if let Some(record) = providers::read_record(line, markers) {
                for item in messages::provider_inputs(query.client, &record) {
                    let name = match item.kind {
                        Kind::Prompt => "User input",
                        Kind::System => "System or injected context",
                        Kind::Assistant => "Assistant text",
                        Kind::Attachment => {
                            attachments += 1;
                            continue;
                        }
                        _ => continue,
                    };
                    if let Some(tokens) = item.tokens {
                        *counts.entry(name).or_insert(0) += tokens;
                    }
                }
            }
            Ok(())
        },
    )?;
    let mut rows = vec![Row::Fact(
        "Source",
        format!("{} journal order", query.client.name()),
    )];
    rows.extend(
        counts
            .into_iter()
            .map(|(name, tokens)| Row::Fact(name, format!("~{}", grouped(tokens)))),
    );
    if attachments > 0 {
        rows.push(Row::Fact(
            "Attachments",
            format!("{attachments} · token counts unavailable"),
        ));
    }
    rows.push(Row::Note(
        "Input and linked results are estimated from visible journal records.",
    ));
    Ok(Report {
        rows,
        show_linked_balance: true,
        boundary: None,
    })
}
