//! Subagents of a Claude Code session. Each one keeps its own log next to the
//! session: `<session>/subagents/agent-<id>.jsonl` with a small `.meta.json`
//! that names the call which started it.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::Deserialize;
use serde_json::{Value, json};
use tiktoken_rs::o200k_base_singleton;

use crate::detail::{self, ContentMeasure, ToolMark, estimate_text};
use crate::facts::FIELDS;
use crate::home::{SLOT_FIELDS, SLOT_MS};
use crate::index::{Request, Session};
use crate::journal::{self, Client, FileStamp, Frame};
use crate::mask::mask;
use crate::story::{AGENTS, CLASS_IDS, CLASSES, Call, destination, target};
use crate::web::digest;

/// Changes when the meaning of a stored figure changes.
const VERSION: u32 = 1;

pub struct File {
    pub path: PathBuf,
    stamp: FileStamp,
}

/// The logs of a session's subagents in a stable order, and what identifies
/// their current contents.
pub fn files(session: &Session) -> (Vec<File>, String) {
    if session.client != Client::Claude {
        return (Vec::new(), String::new());
    }
    let mut files: Vec<File> = std::fs::read_dir(session.path.with_extension("").join("subagents"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let named = path.extension().is_some_and(|ext| ext == "jsonl")
                && path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.starts_with("agent-"));
            let meta = std::fs::symlink_metadata(&path).ok()?;
            (named && meta.is_file()).then(|| File {
                stamp: FileStamp::from_meta(&meta),
                path,
            })
        })
        .collect();
    files.sort_by(|a, b| a.path.cmp(&b.path));
    if files.is_empty() {
        return (files, String::new());
    }
    let all: Vec<_> = files
        .iter()
        .map(|file| format!("{:?}:{:?}", file.path.file_name(), file.stamp))
        .collect();
    let stamp = format!("{VERSION}:{}", digest(&all.join("\n")));
    (files, stamp)
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Meta {
    agent_type: Option<String>,
    description: Option<String>,
    tool_use_id: Option<String>,
}

pub struct Agent {
    pub path: PathBuf,
    pub kind: String,
    pub task: String,
    /// The log's ID of the call that started it.
    pub started_by: Option<String>,
    pub requests: Vec<Request>,
    pub calls: Vec<Call>,
    /// Compactions inside the subagent, as request numbers.
    pub cuts: Vec<usize>,
}

/// Reads one subagent. A request that `seen` already holds was copied from
/// another log and is counted there. `measure` adds sizes and call labels,
/// which only the session view needs.
fn read(
    file: &File,
    seen: &mut HashSet<String>,
    cwd: Option<&str>,
    measure: bool,
) -> Result<Agent> {
    let meta = std::fs::read(file.path.with_extension("meta.json"))
        .ok()
        .and_then(|raw| serde_json::from_slice::<Meta>(&raw).ok())
        .unwrap_or_default();
    let name = file.path.file_stem().and_then(|name| name.to_str());
    let name = digest(name.unwrap_or_default());
    let bpe = o200k_base_singleton();
    let mut requests: Vec<Request> = Vec::new();
    let mut at_sample = HashMap::<String, usize>::new();
    let mut calls: Vec<Call> = Vec::new();
    let mut at_call = HashMap::<String, usize>::new();
    let mut compactions = Vec::new();
    journal::scan(
        &file.path,
        file.stamp,
        0,
        file.stamp.size,
        |offset, line| {
            let Ok(frame) = Frame::read(line) else {
                return Ok(());
            };
            let at = frame.time();
            if let Ok(event) = frame.indexing(Client::Claude, offset) {
                if event.compaction.is_some() {
                    compactions.push(offset);
                }
                if let Some((sample, usage)) = event.request
                    && usage.input + usage.output > 0
                {
                    if let Some(&known) = at_sample.get(&sample) {
                        let request: &mut Request = &mut requests[known];
                        if usage.input + usage.output >= request.usage.input + request.usage.output
                        {
                            request.usage = usage;
                        }
                    } else if seen.insert(sample.clone()) {
                        at_sample.insert(sample.clone(), requests.len());
                        requests.push(Request {
                            sample,
                            offset,
                            at,
                            model: event.model.map(str::to_owned),
                            usage,
                        });
                    }
                }
            }
            let marks = detail::timing_marks(Client::Claude, &frame);
            if marks.is_empty() {
                return Ok(());
            }
            let blocks = measure
                .then(|| serde_json::from_slice::<Value>(line).ok())
                .flatten();
            let block = |field: &str, id: &str| {
                blocks.as_ref()?["message"]["content"]
                    .as_array()?
                    .iter()
                    .find(|block| block[field] == id)
            };
            for mark in marks {
                match mark {
                    // A call copied from another log has no request here.
                    ToolMark::Call(id, tool, _) if !requests.is_empty() => {
                        if at_call.contains_key(id) {
                            continue;
                        }
                        let to = destination(tool);
                        let input = block("id", id).map(|block| &block["input"]);
                        at_call.insert(id.to_owned(), calls.len());
                        calls.push(Call {
                            key: digest(&format!("{name}:{id}")),
                            id: id.to_owned(),
                            offset,
                            result: None,
                            at,
                            took: None,
                            failed: None,
                            exit: None,
                            to,
                            target: input.map_or_else(String::new, |input| {
                                target(tool, &detail::describe_call(tool, input, cwd), to)
                            }),
                            request: requests.len() - 1,
                            sent: input.map(|input| estimate_text(&input.to_string(), bpe)),
                            returned: None,
                            first_read: None,
                            reads: 0,
                        });
                    }
                    ToolMark::Call(..) => {}
                    ToolMark::Result(id, failed) => {
                        let Some(call) = at_call.get(id).map(|&i| &mut calls[i]) else {
                            continue;
                        };
                        if call.result.is_some() {
                            continue;
                        }
                        call.result = Some(offset);
                        call.failed = Some(failed.unwrap_or(false));
                        call.took = at
                            .zip(call.at)
                            .map(|(end, start)| end - start)
                            .filter(|&ms| ms >= 0);
                        call.returned = block("tool_use_id", id)
                            .map(|block| ContentMeasure::inspect(block.get("content")).tokens);
                    }
                }
            }
            Ok(())
        },
    )?;
    let cuts = crate::story::cuts(&requests, &compactions);
    let label = |text: Option<String>, other: &str| {
        text.filter(|text| !text.trim().is_empty())
            .map_or_else(|| other.to_owned(), |text| crate::label(&text, 200))
    };
    Ok(Agent {
        path: file.path.clone(),
        kind: label(meta.agent_type, "Subagent"),
        task: label(meta.description, "No task in the log"),
        started_by: meta.tool_use_id,
        requests,
        calls,
        cuts,
    })
}

/// Every subagent that made a request, and how many logs could not be read.
pub fn collect(
    files: &[File],
    main: &[Request],
    cwd: Option<&str>,
    measure: bool,
) -> (Vec<Agent>, usize) {
    let mut seen: HashSet<String> = main.iter().map(|request| request.sample.clone()).collect();
    let mut unread = 0;
    let mut agents = Vec::new();
    for file in files {
        match read(file, &mut seen, cwd, measure) {
            Ok(agent) if !agent.requests.is_empty() => agents.push(agent),
            Ok(_) => {}
            Err(_) => unread += 1,
        }
    }
    (agents, unread)
}

/// Numbers for Home: `[slot, input, cached, known, requests, subagents,
/// calls, failed, judged, …calls by class]`.
pub const ROW: usize = 9;

pub fn figures(agents: &[Agent], unread: usize) -> Value {
    let mut slots = BTreeMap::<i64, [i64; ROW - 1 + CLASSES]>::new();
    for agent in agents {
        let times = crate::home::times(&agent.requests, None);
        let slot = |request: usize| times[request].div_euclid(SLOT_MS) * SLOT_MS;
        for (i, request) in agent.requests.iter().enumerate() {
            let row = slots.entry(slot(i)).or_insert([0; ROW - 1 + CLASSES]);
            row[0] += request.usage.input;
            if let Some(cached) = request.usage.cached {
                row[1] += cached;
                row[2] += request.usage.input;
            }
            row[3] += 1;
            row[4] += i64::from(i == 0);
        }
        for call in &agent.calls {
            let row = slots
                .entry(slot(call.request))
                .or_insert([0; ROW - 1 + CLASSES]);
            row[5] += 1;
            row[6] += i64::from(call.failed == Some(true));
            row[7] += i64::from(call.failed.is_some());
            row[ROW - 1 + call.to] += 1;
        }
    }
    let rows: Vec<Vec<i64>> = slots
        .into_iter()
        .map(|(start, row)| std::iter::once(start).chain(row).collect())
        .collect();
    json!({ "unread": unread, "rows": rows })
}

/// Adds subagents to the slots of the main agent, so that a page never shows
/// one part without the other. `facts` stay unknown when they are unknown.
pub fn merge(slots: &mut Vec<Value>, facts: &mut Value, figures: &Value, since: Option<i64>) {
    let add = |cell: &mut Value, value: &Value| {
        *cell = json!(cell.as_i64().unwrap_or(0) + value.as_i64().unwrap_or(0));
    };
    let row_at = |rows: &mut Vec<Value>, at: i64, width: usize| -> usize {
        let place = rows.partition_point(|row| row[0].as_i64().is_some_and(|start| start < at));
        if rows.get(place).is_none_or(|row| row[0] != at) {
            let mut row = vec![0; width];
            row[0] = at;
            rows.insert(place, json!(row));
        }
        place
    };
    let field = |name: &str| SLOT_FIELDS.iter().position(|field| *field == name);
    for sub in figures["rows"].as_array().into_iter().flatten() {
        let at = sub[0].as_i64().unwrap_or(0);
        if since.is_some_and(|since| at < since) {
            continue;
        }
        let place = row_at(slots, at, SLOT_FIELDS.len());
        for (name, from) in [
            ("burn", 1),
            ("cached", 2),
            ("known", 3),
            ("requests", 4),
            ("sub", 1),
            ("subs", 5),
        ] {
            if let Some(to) = field(name) {
                add(&mut slots[place][to], &sub[from]);
            }
        }
        let Some(rows) = facts.get_mut("rows").and_then(Value::as_array_mut) else {
            continue;
        };
        let head = 1 + FIELDS.len();
        let place = row_at(rows, at, head + 2 * CLASSES);
        let row = &mut rows[place];
        // calls, failed, judged follow the iterations.
        for i in 0..3 {
            add(&mut row[2 + i], &sub[6 + i]);
        }
        // What a subagent burned went to the subagent, whatever it read.
        add(&mut row[head + AGENTS], &sub[1]);
        for class in 0..CLASSES {
            add(&mut row[head + CLASSES + class], &sub[ROW + class]);
        }
    }
}

/// Subagents for the session view, with the key of the call that started
/// each one when the log links them.
pub fn json(agents: &[Agent], main: &[Call]) -> Value {
    let keys: HashMap<&str, &str> = main
        .iter()
        .chain(agents.iter().flat_map(|agent| &agent.calls))
        .map(|call| (call.id.as_str(), call.key.as_str()))
        .collect();
    json!(
        agents
            .iter()
            .map(|agent| json!({
                "kind": mask(&agent.kind).0,
                "task": mask(&agent.task).0,
                "parent": agent.started_by.as_deref().and_then(|id| keys.get(id)),
                "requests": agent.requests.iter().map(|request| json!([
                    request.at, request.usage.input, request.usage.cached, request.usage.output,
                ])).collect::<Vec<_>>(),
                "cuts": agent.cuts,
                "calls": agent.calls.iter().map(|call| json!({
                    "key": call.key, "at": call.at, "took": call.took, "failed": call.failed,
                    "exit": call.exit, "to": CLASS_IDS[call.to], "target": mask(&call.target).0,
                    "request": call.request, "sent": call.sent, "returned": call.returned,
                    "in": Value::Null, "reads": 0,
                })).collect::<Vec<_>>(),
            }))
            .collect::<Vec<_>>()
    )
}

/// The log that holds a call, and the call.
pub fn find<'a>(agents: &'a [Agent], key: &str) -> Option<(&'a Path, &'a Call)> {
    agents.iter().find_map(|agent| {
        let call = agent.calls.iter().find(|call| call.key == key)?;
        Some((agent.path.as_path(), call))
    })
}
