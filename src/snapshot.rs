//! Exact contents of Claude requests from the journal's request snapshots.
//!
//! Claude Code records an `api-request` per model request: its id, the request
//! it extends (`base`), how many of that request's messages it keeps (`keep`)
//! and the hashes of the messages it appends (`tail`). `api-request-shape`
//! holds the system blocks and tool definitions, `api-request-blob` holds some
//! message bodies, and every usage sample names its request in `requestRef`.
//! A body hash is the SHA-256 of the compact, key-sorted message JSON, so the
//! remaining bodies are matched against the transcript's user and assistant
//! lines. Bodies are estimated once and dropped.

use std::collections::{HashMap, HashSet};

use anyhow::Result;
use serde::Deserialize;
use serde_json::value::RawValue;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tiktoken_rs::o200k_base_singleton;

use crate::detail::{describe_call, estimate_text};
use crate::index::{Request, Session};
use crate::journal;
use crate::messages::{Item, Kind, Sums};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record<'a> {
    #[serde(rename = "type")]
    kind: &'a str,
    #[serde(default)]
    is_sidechain: bool,
    session_id: Option<&'a str>,
    agent_id: Option<&'a str>,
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
    query_source: Option<&'a str>,
}

struct Delta {
    offset: i64,
    source: Option<String>,
    base: Option<String>,
    keep: usize,
    tail: Vec<String>,
    shape: Option<String>,
}

pub struct Group {
    pub name: String,
    pub items: Vec<(String, i64)>,
}

impl Group {
    pub fn total(&self) -> i64 {
        self.items.iter().map(|(_, tokens)| tokens).sum()
    }
}

pub struct Snapshot {
    /// Per request: the message sums when its request was reconstructed.
    pub sums: Vec<Option<Sums>>,
    /// Per request: the index into `shapes` of its system and tool definitions.
    pub shape_of: Vec<Option<usize>>,
    pub shapes: Vec<Vec<Group>>,
    pub boundary_before: Vec<bool>,
    units: Vec<Option<Vec<Item>>>,
    members: Vec<Option<Vec<u32>>>,
    /// Factor applied to o200k estimates to match the provider's counts.
    pub ratio: f64,
}

impl Snapshot {
    pub fn items_for(&self, request: usize) -> Option<impl Iterator<Item = &Item>> {
        let members = self.members.get(request)?.as_ref()?;
        Some(
            members
                .iter()
                .filter_map(|unit| self.units[*unit as usize].as_ref())
                .flatten(),
        )
    }

    /// Token sums per reconstructed request, grouped by the caller's classes.
    pub fn split_by<const N: usize>(
        &self,
        class: impl Fn(&Item) -> usize,
    ) -> Vec<Option<[i64; N]>> {
        let units: Vec<[i64; N]> = self
            .units
            .iter()
            .map(|unit| {
                let mut sums = [0; N];
                for item in unit.iter().flatten() {
                    sums[class(item)] += item.tokens.unwrap_or(0);
                }
                sums
            })
            .collect();
        self.members
            .iter()
            .map(|members| {
                members.as_ref().map(|members| {
                    let mut sums = [0; N];
                    for &unit in members {
                        for (sum, value) in sums.iter_mut().zip(units[unit as usize]) {
                            *sum += value;
                        }
                    }
                    sums
                })
            })
            .collect()
    }

    /// First request whose saved membership establishes each tool receipt.
    pub fn receipts(&self) -> HashMap<&str, usize> {
        let mut receipts = HashMap::new();
        let mut seen = vec![false; self.units.len()];
        for (request, membership) in self.members.iter().enumerate() {
            for &unit in membership.iter().flatten() {
                let unit = unit as usize;
                if std::mem::replace(&mut seen[unit], true) {
                    continue;
                }
                for item in self.units[unit].iter().flatten() {
                    if matches!(item.kind, Kind::Result | Kind::Attachment)
                        && let Some(id) = &item.call_id
                    {
                        receipts.entry(id.as_str()).or_insert(request);
                    }
                }
            }
        }
        receipts
    }

    /// Message identities give a multiset comparison even if a request
    /// reorders, replaces or reuses part of its previous history.
    pub fn changes(&self, before: usize, after: usize) -> Option<(Sums, Sums)> {
        let before = self.members.get(before)?.as_ref()?;
        let after = self.members.get(after)?.as_ref()?;
        let mut changes = HashMap::<u32, i64>::new();
        for unit in before {
            *changes.entry(*unit).or_default() -= 1;
        }
        for unit in after {
            *changes.entry(*unit).or_default() += 1;
        }
        let mut added = Sums::default();
        let mut removed = Sums::default();
        for (unit, count) in changes {
            let sums = if count > 0 { &mut added } else { &mut removed };
            for _ in 0..count.unsigned_abs() {
                if let Some(items) = &self.units[unit as usize] {
                    items.iter().for_each(|item| sums.add(item));
                } else {
                    sums.missing += 1;
                }
            }
        }
        Some((added, removed))
    }
}

fn digest(value: &Value) -> String {
    format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(value).unwrap_or_default())
    )
}

pub fn collect(session: &Session, requests: &[Request]) -> Result<Option<Snapshot>> {
    let own = |record: &Record<'_>| {
        !record.is_sidechain
            && record.agent_id.is_none()
            && record.session_id.is_none_or(|id| id == session.native_id())
    };
    // Pass 1: request deltas, references, tool names and assistant bodies.
    let mut deltas: HashMap<String, Delta> = HashMap::new();
    let mut refs: HashMap<i64, String> = HashMap::new();
    let mut tools: HashMap<String, (String, String)> = HashMap::new();
    let mut assistant: HashMap<String, Vec<Value>> = HashMap::new();
    let mut reported: HashMap<String, i64> = HashMap::new();
    let mut output: HashMap<String, i64> = HashMap::new();
    let cwd = session.cwd.as_deref();
    let learn_tools = |content: &Value, tools: &mut HashMap<String, (String, String)>| {
        for block in content.as_array().into_iter().flatten() {
            if block["type"] == "tool_use"
                && let (Some(id), Some(name)) = (block["id"].as_str(), block["name"].as_str())
            {
                tools.entry(id.to_owned()).or_insert_with(|| {
                    (name.to_owned(), describe_call(name, &block["input"], cwd))
                });
            }
        }
    };
    let api = memchr::memmem::Finder::new(b"\"api-request");
    let assistant_line = memchr::memmem::Finder::new(b"\"assistant\"");
    journal::scan(
        &session.path,
        session.stamp,
        0,
        session.offset,
        |offset, line| {
            if api.find(line).is_none() && assistant_line.find(line).is_none() {
                return Ok(());
            }
            let Ok(record) = serde_json::from_slice::<Record<'_>>(line) else {
                return Ok(());
            };
            if !own(&record) {
                return Ok(());
            }
            match record.kind {
                "api-request" => {
                    if let (Some(id), Some(keep), Some(tail)) =
                        (record.id, record.keep, record.tail)
                    {
                        deltas.entry(id.to_owned()).or_insert(Delta {
                            offset,
                            source: record.query_source.map(str::to_owned),
                            base: record.base.map(str::to_owned),
                            keep,
                            tail: tail.into_iter().map(str::to_owned).collect(),
                            shape: record.shape_hash.map(str::to_owned),
                        });
                    }
                }
                "api-request-blob" => {
                    if let Some(body) = record.message
                        && memchr::memmem::find(body.get().as_bytes(), b"tool_use").is_some()
                        && let Ok(value) = serde_json::from_str::<Value>(body.get())
                    {
                        learn_tools(&value["content"], &mut tools);
                    }
                }
                "assistant" => {
                    if let Some(reference) = record.request_ref {
                        refs.insert(offset, reference.to_owned());
                    }
                    if let Some(message) = record.message
                        && let Ok(value) = serde_json::from_str::<Value>(message.get())
                        && let Some(id) = value["id"].as_str()
                    {
                        learn_tools(&value["content"], &mut tools);
                        if let Some(thinking) =
                            value["usage"]["output_tokens_details"]["thinking_tokens"].as_i64()
                        {
                            reported.insert(id.to_owned(), thinking);
                        }
                        if let Some(tokens) = value["usage"]["output_tokens"].as_i64() {
                            output.insert(id.to_owned(), tokens);
                        }
                        let blocks = assistant.entry(id.to_owned()).or_default();
                        for block in value["content"].as_array().into_iter().flatten() {
                            if !blocks.contains(block) {
                                blocks.push(block.clone());
                            }
                        }
                    }
                }
                _ => {}
            }
            Ok(())
        },
    )?;
    if deltas.is_empty() {
        return Ok(None);
    }

    // Resolve each request's message list by replaying its delta chain.
    let mut hashes: Vec<String> = Vec::new();
    let mut index: HashMap<String, u32> = HashMap::new();
    let mut intern = |hash: &str| -> u32 {
        if let Some(&i) = index.get(hash) {
            return i;
        }
        let i = hashes.len() as u32;
        hashes.push(hash.to_owned());
        index.insert(hash.to_owned(), i);
        i
    };
    let mut resolved: HashMap<String, Option<Vec<u32>>> = HashMap::new();
    let mut resolve = |id: &str| -> Option<Vec<u32>> {
        let mut chain = Vec::new();
        let mut next = Some(id.to_owned());
        let mut start: Vec<u32> = Vec::new();
        while let Some(current) = next {
            if let Some(done) = resolved.get(&current) {
                start = done.clone()?;
                break;
            }
            let delta = deltas.get(&current)?;
            chain.push(current.clone());
            next = delta.base.clone();
            if chain.len() > 100_000 {
                return None;
            }
        }
        let mut messages = start;
        for current in chain.iter().rev() {
            let delta = &deltas[current];
            if delta.keep > messages.len() {
                resolved.insert(current.clone(), None);
                return None;
            }
            messages.truncate(delta.keep);
            messages.extend(delta.tail.iter().map(|hash| intern(hash)));
            resolved.insert(current.clone(), Some(messages.clone()));
        }
        Some(messages)
    };
    let mut members: Vec<Option<Vec<u32>>> = Vec::with_capacity(requests.len());
    let mut shape_hash_of: Vec<Option<String>> = Vec::with_capacity(requests.len());
    for request in requests {
        let reference = refs.get(&request.offset);
        members.push(reference.and_then(|id| resolve(id)));
        shape_hash_of.push(
            reference
                .and_then(|id| deltas.get(id))
                .and_then(|delta| delta.shape.clone()),
        );
    }
    let mut boundary_before = vec![false; requests.len()];
    for (i, requests) in requests.windows(2).enumerate() {
        let pair = refs
            .get(&requests[0].offset)
            .zip(refs.get(&requests[1].offset));
        boundary_before[i + 1] = pair.is_some_and(|(before, after)| {
            before == after
                || deltas
                    .get(before)
                    .zip(deltas.get(after))
                    .is_some_and(|(before, after)| {
                        before.offset >= after.offset
                            || before
                                .source
                                .as_ref()
                                .zip(after.source.as_ref())
                                .is_some_and(|(before, after)| before != after)
                    })
        });
    }
    let needed: HashSet<&str> = hashes.iter().map(String::as_str).collect();
    let wanted_shapes: HashSet<String> = shape_hash_of.iter().flatten().cloned().collect();

    // Calibrate o200k to this session's tokenizer with the provider's own
    // counts: visible output (text and call arguments) against the reported
    // output minus thinking.
    let bpe = o200k_base_singleton();
    let (mut provider, mut local) = (0i64, 0i64);
    for (id, blocks) in &assistant {
        let visible: i64 = blocks
            .iter()
            .map(|block| match block["type"].as_str() {
                Some("text") => estimate_text(block["text"].as_str().unwrap_or_default(), bpe),
                Some("tool_use") => estimate_text(&block["input"].to_string(), bpe),
                _ => 0,
            })
            .sum();
        let reported_output =
            output.get(id).copied().unwrap_or(0) - reported.get(id).copied().unwrap_or(0);
        if visible > 0 && reported_output > 0 {
            provider += reported_output;
            local += visible;
        }
    }
    let ratio = if local >= 2_000 {
        (provider as f64 / local as f64).clamp(0.8, 2.0)
    } else {
        1.0
    };

    // Pass 2: estimate every needed body once. Provider deltas support the
    // calibration for model output and tool results; other text stays raw.
    let scaled = |text: &str| (estimate_text(text, bpe) as f64 * ratio).round() as i64;
    let raw = |text: &str| estimate_text(text, bpe);
    let mut units: Vec<Option<Vec<Item>>> = vec![None; hashes.len()];
    let mut shapes: Vec<Vec<Group>> = Vec::new();
    let mut shape_index: HashMap<String, usize> = HashMap::new();
    let mut run: Vec<Value> = Vec::new();
    let fill = |value: &Value, units: &mut Vec<Option<Vec<Item>>>, thinking: Option<i64>| {
        let hash = digest(value);
        if needed.contains(hash.as_str())
            && let Some(&i) = index.get(&hash)
            && units[i as usize].is_none()
        {
            units[i as usize] = Some(items(value, &tools, thinking, &scaled, &raw));
        }
    };
    // Transcript assistant bodies first: they carry the provider's thinking
    // count, which a blob copy of the same body lacks.
    for (id, blocks) in &assistant {
        fill(
            &json!({ "role": "assistant", "content": blocks }),
            &mut units,
            reported.get(id).copied(),
        );
    }
    let user_line = memchr::memmem::Finder::new(b"\"user\"");
    journal::scan(
        &session.path,
        session.stamp,
        0,
        session.offset,
        |_, line| {
            if api.find(line).is_none()
                && user_line.find(line).is_none()
                && assistant_line.find(line).is_none()
            {
                return Ok(());
            }
            let Ok(record) = serde_json::from_slice::<Record<'_>>(line) else {
                return Ok(());
            };
            if !own(&record) {
                return Ok(());
            }
            match record.kind {
                // Parallel tool results are one request message but separate
                // transcript lines; a session-owned assistant record ends the run.
                "assistant" => {
                    if run.len() > 1 {
                        fill(&json!({ "role": "user", "content": run }), &mut units, None);
                    }
                    run.clear();
                }
                "api-request-blob" => {
                    if let (Some(hash), Some(body)) = (record.hash, record.message)
                        && needed.contains(hash)
                        && let Ok(value) = serde_json::from_str::<Value>(body.get())
                    {
                        fill(&value, &mut units, None);
                    }
                }
                "api-request-shape" => {
                    if let (Some(hash), Some(body)) = (record.shape_hash, record.shape)
                        && wanted_shapes.contains(hash)
                        && !shape_index.contains_key(hash)
                        && let Ok(value) = serde_json::from_str::<Value>(body.get())
                    {
                        shape_index.insert(hash.to_owned(), shapes.len());
                        shapes.push(shape_groups(&value, &raw));
                    }
                }
                "user" => {
                    let Some(message) = record.message else {
                        return Ok(());
                    };
                    let Ok(value) = serde_json::from_str::<Value>(message.get()) else {
                        return Ok(());
                    };
                    let content = value["content"].clone();
                    fill(
                        &json!({ "role": "user", "content": content }),
                        &mut units,
                        None,
                    );
                    if let Some(text) = content.as_str() {
                        fill(
                            &json!({ "role": "user", "content": [{ "type": "text", "text": text }] }),
                            &mut units,
                            None,
                        );
                        run.push(json!({ "type": "text", "text": text }));
                    } else {
                        run.extend(content.as_array().into_iter().flatten().cloned());
                    }
                }
                _ => {}
            }
            Ok(())
        },
    )?;
    if run.len() > 1 {
        fill(&json!({ "role": "user", "content": run }), &mut units, None);
    }

    let unit_sums: Vec<Option<Sums>> = units
        .iter()
        .map(|unit| {
            unit.as_ref().map(|items| {
                let mut sums = Sums::default();
                items.iter().for_each(|item| sums.add(item));
                sums
            })
        })
        .collect();
    let sums = members
        .iter()
        .map(|list| {
            list.as_ref().map(|list| {
                let mut sums = Sums::default();
                for unit in list {
                    match &unit_sums[*unit as usize] {
                        Some(unit) => sums.add_all(unit),
                        None => sums.missing += 1,
                    }
                }
                sums
            })
        })
        .collect();
    let shape_of = shape_hash_of
        .iter()
        .map(|hash| {
            hash.as_ref()
                .and_then(|hash| shape_index.get(hash).copied())
        })
        .collect();
    Ok(Some(Snapshot {
        sums,
        shape_of,
        shapes,
        boundary_before,
        units,
        members,
        ratio,
    }))
}

fn shape_groups(shape: &Value, estimate: &impl Fn(&str) -> i64) -> Vec<Group> {
    let mut system = Group {
        name: "System prompt".into(),
        items: Vec::new(),
    };
    for (i, block) in shape["system"].as_array().into_iter().flatten().enumerate() {
        let text = block["text"]
            .as_str()
            .map_or_else(|| block.to_string(), str::to_owned);
        system
            .items
            .push((format!("System block {}", i + 1), estimate(&text)));
    }
    let mut builtin = Group {
        name: "System tools".into(),
        items: Vec::new(),
    };
    let mut mcp = Group {
        name: "MCP tools".into(),
        items: Vec::new(),
    };
    for tool in shape["tools"].as_array().into_iter().flatten() {
        let name = tool["name"].as_str().unwrap_or("tool").to_owned();
        let tokens = estimate(&tool.to_string());
        if name.starts_with("mcp__") {
            mcp.items.push((name, tokens))
        } else {
            builtin.items.push((name, tokens))
        }
    }
    [system, builtin, mcp]
        .into_iter()
        .filter(|group| !group.items.is_empty())
        .collect()
}

fn items(
    message: &Value,
    tools: &HashMap<String, (String, String)>,
    thinking: Option<i64>,
    estimate: &impl Fn(&str) -> i64,
    raw: &impl Fn(&str) -> i64,
) -> Vec<Item> {
    let mut out = Vec::new();
    let item = |kind, tool: Option<&str>, label: String, tokens| Item {
        kind,
        tool: tool.map(str::to_owned),
        label,
        tokens,
        call_id: None,
        preview: None,
    };
    let blocks: Vec<Value> = match &message["content"] {
        Value::String(text) => vec![json!({ "type": "text", "text": text })],
        Value::Array(blocks) => blocks.clone(),
        _ => Vec::new(),
    };
    let assistant = message["role"] == "assistant";
    let system_role = !assistant && message["role"] != "user";
    let mut hidden_thinking = false;
    let mut visible_thinking = 0;
    for block in &blocks {
        let first = out.len();
        match (assistant, block["type"].as_str()) {
            (false, Some("text")) => {
                let text = block["text"].as_str().unwrap_or_default();
                let tokens = Some(raw(text));
                let lead = text.trim_start();
                let (kind, label) = if system_role {
                    (Kind::System, "System message".to_owned())
                } else if text
                    .starts_with("This session is being continued from a previous conversation")
                {
                    (Kind::Summary, "Compaction summary".to_owned())
                } else if let Some(rest) =
                    text.strip_prefix("The user sent a new message while you were working:")
                {
                    let first = rest
                        .lines()
                        .find(|line| !line.trim().is_empty())
                        .unwrap_or_default();
                    (
                        Kind::Prompt,
                        format!("Follow-up · {}", clip(first.trim(), 80)),
                    )
                } else if text.contains("<system-reminder>") {
                    let label = if text.contains("claudeMd") || text.contains("CLAUDE.md") {
                        "Memory files"
                    } else if text.contains("skills") || text.contains("Skill") {
                        "Skills and commands"
                    } else {
                        "System reminder"
                    };
                    (Kind::System, label.to_owned())
                } else if lead.starts_with('<')
                    || lead.starts_with("Caveat:")
                    || lead.starts_with("[Request interrupted")
                {
                    (
                        Kind::System,
                        "Command, hook or notification text".to_owned(),
                    )
                } else {
                    let first = text
                        .lines()
                        .find(|line| !line.trim().is_empty())
                        .unwrap_or_default();
                    (Kind::Prompt, clip(first, 90))
                };
                out.push(item(kind, None, label, tokens));
            }
            (false, Some("tool_addition")) => {
                out.push(item(
                    Kind::System,
                    None,
                    "Tool additions".into(),
                    Some(raw(&block.to_string())),
                ));
            }
            (false, Some("tool_result")) => {
                let (name, label) = block["tool_use_id"]
                    .as_str()
                    .and_then(|id| tools.get(id))
                    .map_or(("tool", "Tool result"), |(name, label)| {
                        (name.as_str(), label.as_str())
                    });
                match &block["content"] {
                    Value::String(text) => out.push(item(
                        Kind::Result,
                        Some(name),
                        label.into(),
                        Some(estimate(text)),
                    )),
                    Value::Array(parts) => {
                        let text: Vec<&str> = parts
                            .iter()
                            .filter_map(|part| part["text"].as_str())
                            .collect();
                        if !text.is_empty() {
                            out.push(item(
                                Kind::Result,
                                Some(name),
                                label.into(),
                                Some(estimate(&text.join("\n"))),
                            ));
                        }
                        for part in parts.iter().filter(|part| part["type"] == "image") {
                            out.push(item(
                                Kind::Attachment,
                                Some(name),
                                format!("{label} · image"),
                                image_tokens(part),
                            ));
                        }
                        for _ in parts.iter().filter(|part| part["type"] == "document") {
                            out.push(item(
                                Kind::Attachment,
                                Some(name),
                                format!("{label} · document"),
                                None,
                            ));
                        }
                    }
                    _ => {}
                }
                if out.len() == first {
                    out.push(item(Kind::Result, Some(name), label.into(), None));
                }
            }
            (false, Some("image")) => out.push(item(
                Kind::Attachment,
                None,
                "Image".into(),
                image_tokens(block),
            )),
            (false, Some("document")) => {
                out.push(item(Kind::Attachment, None, "Document".into(), None))
            }
            (true, Some("text")) => {
                out.push(item(
                    Kind::Assistant,
                    None,
                    "Assistant text".into(),
                    Some(estimate(block["text"].as_str().unwrap_or_default())),
                ));
            }
            (true, Some("thinking")) => {
                let text = block["thinking"].as_str().unwrap_or_default();
                if text.is_empty() {
                    hidden_thinking = true;
                } else {
                    let tokens = estimate(text);
                    visible_thinking += tokens;
                    out.push(item(Kind::Thinking, None, "Thinking".into(), Some(tokens)));
                }
            }
            (true, Some("redacted_thinking")) => hidden_thinking = true,
            (true, Some("tool_use")) => {
                let name = block["name"].as_str().unwrap_or("tool");
                let label = tools
                    .get(block["id"].as_str().unwrap_or_default())
                    .map_or_else(|| name.to_owned(), |(_, label)| label.clone());
                out.push(item(
                    Kind::Call,
                    Some(name),
                    label,
                    Some(estimate(&block["input"].to_string())),
                ));
            }
            _ => {}
        }
        let call_id = match block["type"].as_str() {
            Some("tool_use") if assistant => block["id"].as_str(),
            Some("tool_result") if !assistant => block["tool_use_id"].as_str(),
            _ => None,
        };
        if let Some(id) = call_id {
            for item in &mut out[first..] {
                item.call_id = Some(id.to_owned());
            }
        }
    }
    if hidden_thinking {
        let tokens = thinking.map(|reported| (reported - visible_thinking).max(0));
        out.push(item(
            Kind::Thinking,
            None,
            "Thinking (provider count)".into(),
            tokens,
        ));
    }
    out
}

fn clip(text: &str, chars: usize) -> String {
    let mut out: String = text.chars().take(chars).collect();
    if text.chars().count() > chars {
        out.push('…');
    }
    out
}

/// Estimated input tokens of a base64 image. Claude scales the long edge to
/// at most 2576 px and charges one token per 28×28 px patch. Provider deltas
/// for requests that added a single screenshot confirmed this scale.
fn image_tokens(block: &Value) -> Option<i64> {
    let data = block["source"]["data"].as_str()?;
    let bytes = decode_base64(&data[..data.len().min(256 * 1024)]);
    let (width, height) = dimensions(&bytes)?;
    let (mut w, mut h) = (f64::from(width), f64::from(height));
    let long = w.max(h);
    if long > 2576.0 {
        let scale = 2576.0 / long;
        w *= scale;
        h *= scale;
    }
    Some(((w / 28.0).ceil() * (h / 28.0).ceil()) as i64)
}

fn dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    let be16 = |i: usize| Some(u32::from(*bytes.get(i)?) << 8 | u32::from(*bytes.get(i + 1)?));
    let be32 = |i: usize| Some(u32::from_be_bytes(bytes.get(i..i + 4)?.try_into().ok()?));
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some((be32(16)?, be32(20)?));
    }
    if bytes.starts_with(b"GIF8") {
        let le16 = |i: usize| Some(u32::from(*bytes.get(i)?) | u32::from(*bytes.get(i + 1)?) << 8);
        return Some((le16(6)?, le16(8)?));
    }
    if bytes.starts_with(&[0xFF, 0xD8]) {
        let mut i = 2;
        while i + 9 < bytes.len() {
            if bytes[i] != 0xFF {
                i += 1;
                continue;
            }
            let marker = bytes[i + 1];
            if matches!(marker, 0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF) {
                return Some((be16(i + 7)?, be16(i + 5)?));
            }
            if marker == 0xD8 || marker == 0x01 || (0xD0..=0xD7).contains(&marker) {
                i += 2;
                continue;
            }
            i += 2 + be16(i + 2)? as usize;
        }
    }
    None
}

fn decode_base64(text: &str) -> Vec<u8> {
    let value = |c: u8| match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'+' | b'-' => Some(62),
        b'/' | b'_' => Some(63),
        _ => None,
    };
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let (mut buffer, mut bits) = (0u32, 0);
    for byte in text.bytes() {
        let Some(v) = value(byte) else {
            if byte == b'=' {
                break;
            }
            continue;
        };
        buffer = buffer << 6 | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
            buffer &= (1 << bits) - 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_png_and_jpeg_dimensions() {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend(800u32.to_be_bytes());
        png.extend(600u32.to_be_bytes());
        assert_eq!(dimensions(&png), Some((800, 600)));
        let jpeg = [
            0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x04, 0, 0, 0xFF, 0xC0, 0x00, 0x11, 0x08, 0x01, 0x2C,
            0x01, 0x90, 0x03,
        ];
        assert_eq!(dimensions(&jpeg), Some((400, 300)));
    }

    #[test]
    fn image_tokens_follow_the_scaling_rule() {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend(3000u32.to_be_bytes());
        png.extend(2000u32.to_be_bytes());
        let encoded = encode(&png);
        let tokens =
            image_tokens(&json!({ "source": { "type": "base64", "data": encoded } })).unwrap();
        // 3000×2000 scales to 2576×1717: 92 × 62 patches.
        assert_eq!(tokens, 92 * 62);
    }

    fn encode(bytes: &[u8]) -> String {
        const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in bytes.chunks(3) {
            let n = chunk
                .iter()
                .enumerate()
                .fold(0u32, |n, (i, b)| n | u32::from(*b) << (16 - 8 * i));
            for i in 0..=chunk.len() {
                out.push(ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char);
            }
        }
        out
    }
}
