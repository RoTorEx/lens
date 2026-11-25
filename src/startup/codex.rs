use std::collections::BTreeMap;

use anyhow::Result;
use serde_json::{Map, Value};
use tiktoken_rs::o200k_base_singleton;

use super::{
    Category, Method, SessionSample, Snapshot, Source, instruction_version, launch_fingerprint,
    metadata,
};
use crate::detail::estimate_text;
use crate::index::{Request, Session};
use crate::journal::{self, Client, Frame};
use crate::titles::codex_user_blocks;

#[derive(Default, PartialEq, Eq)]
enum Probe {
    #[default]
    Missing,
    Hi,
    Other,
    Repeated,
}

impl Probe {
    fn record(&mut self, plain_hi: bool) {
        *self = if *self != Self::Missing {
            Self::Repeated
        } else if plain_hi {
            Self::Hi
        } else {
            Self::Other
        };
    }
}

#[derive(Default)]
struct Startup {
    categories: BTreeMap<&'static str, Category>,
    model: Option<String>,
    client_version: Option<String>,
    workspace: Option<String>,
    harness_version: Option<String>,
    capacity: Option<i64>,
    originator: Option<String>,
    provider: Option<String>,
    approval_policy: Option<String>,
    sandbox: Option<String>,
    effort: Option<String>,
    first_response: bool,
    opening: Probe,
    submitted: Probe,
    settings: Map<String, Value>,
    saw_frame: bool,
    fresh: bool,
    started_turns: usize,
    turn_contexts: usize,
}

fn plain_hi(text: Option<&str>) -> bool {
    text == Some("hi")
}

impl Startup {
    fn record_settings(&mut self, payload: &Value, fields: &[&str]) {
        for &key in fields {
            if let Some(value) = payload.get(key).filter(|value| !value.is_null()) {
                self.settings.insert(key.into(), value.clone());
            } else {
                self.settings.remove(key);
            }
        }
    }

    fn add(
        &mut self,
        category: &'static str,
        text: &str,
        name: Option<&str>,
        reason: Option<&str>,
    ) {
        if text.trim().is_empty() {
            return;
        }
        let tokens = estimate_text(text, o200k_base_singleton());
        let row = self.categories.entry(category).or_insert_with(|| Category {
            name: category.into(),
            tokens: 0,
            deferred: false,
            sources: Vec::new(),
        });
        row.tokens += tokens;
        if let Some(name) = metadata(name) {
            row.sources.push(Source {
                name,
                tokens: Some(tokens),
                reason: metadata(reason),
            });
        }
    }

    fn message(&mut self, role: &str, text: &str, installed: Option<&str>) {
        if role == "user" {
            if let Some(body) = instructions(text) {
                self.instructions(body, installed);
            } else if text.trim_start().starts_with("<environment_context>") {
                self.add("Client context", text, Some("Environment context"), None);
            } else {
                self.add("Opening messages", text, None, None);
            }
            return;
        }
        if role == "system" {
            self.add("System prompt", text, None, None);
            return;
        }

        let mut remainder = text;
        for (start, end, category, name) in [
            ("<skills>", "</skills>", "Skills", "Skill catalog"),
            (
                "<mcp_server_instructions>",
                "</mcp_server_instructions>",
                "MCP server instructions",
                "Server instructions",
            ),
        ] {
            if let Some((before, contents, after)) = tag(remainder, start, end) {
                self.developer_text(before);
                if category == "Skills" {
                    self.skills(contents);
                } else {
                    self.add(
                        category,
                        contents,
                        Some(name),
                        Some("Recorded server instructions"),
                    );
                }
                remainder = after;
            }
        }
        self.developer_text(remainder);
    }

    fn developer_text(&mut self, text: &str) {
        let mut offset = 0;
        for line in text.split_inclusive('\n') {
            let heading = line.trim_end();
            if matches!(heading, "# Skills" | "## Skills") {
                let depth = heading.bytes().take_while(|ch| *ch == b'#').count();
                let rest = &text[offset + line.len()..];
                let end = rest
                    .match_indices('\n')
                    .find_map(|(index, _)| {
                        let candidate = &rest[index + 1..];
                        let level = candidate.bytes().take_while(|ch| *ch == b'#').count();
                        (level > 0 && level <= depth && candidate[level..].starts_with(' '))
                            .then_some(index + 1)
                    })
                    .unwrap_or(rest.len());
                self.add("Client context", &text[..offset], None, None);
                self.skills(&text[offset..offset + line.len() + end]);
                self.add("Client context", &rest[end..], None, None);
                return;
            }
            offset += line.len();
        }
        self.add("Client context", text, None, None);
    }

    fn skills(&mut self, text: &str) {
        let sources: Vec<_> = text
            .lines()
            .skip_while(|line| line.trim() != "### Available skills")
            .skip(1)
            .take_while(|line| !line.starts_with("### "))
            .filter_map(skill_source)
            .collect();
        if sources.is_empty() {
            self.add(
                "Skills",
                text,
                Some("Skill catalog"),
                Some("Descriptions visible at startup"),
            );
        } else {
            self.add("Skills", text, None, None);
            if let Some(category) = self.categories.get_mut("Skills") {
                category.sources.extend(sources);
            }
        }
    }

    fn instructions(&mut self, body: &str, installed: Option<&str>) {
        if let Some((before, after, core)) = installed
            .map(str::trim)
            .filter(|core| !core.is_empty())
            .and_then(|core| body.split_once(core).map(|(a, b)| (a, b, core)))
        {
            self.harness_version = instruction_version(core);
            self.add(
                "Instructions",
                core,
                Some("User AGENTS.md"),
                Some("Matched the installed file"),
            );
            self.add(
                "Instructions",
                before,
                Some("Other recorded instructions"),
                None,
            );
            self.add(
                "Instructions",
                after,
                Some("Other recorded instructions"),
                None,
            );
        } else {
            self.harness_version = self
                .harness_version
                .take()
                .or_else(|| instruction_version(body));
            self.add(
                "Instructions",
                body,
                Some("Recorded AGENTS.md block"),
                Some("Recorded instruction block"),
            );
        }
    }

    fn item(&mut self, payload: &Value, installed: Option<&str>) -> Result<()> {
        match payload["type"].as_str() {
            Some("additional_tools") => {
                if let Some(tools) = payload["tools"].as_array() {
                    for tool in tools {
                        let name = tool["name"].as_str();
                        let category = if name.is_some_and(|name| name.starts_with("mcp__")) {
                            "MCP tools"
                        } else {
                            "Recorded tool schemas"
                        };
                        self.add(
                            category,
                            &serde_json::to_string(tool)?,
                            name,
                            Some("Schema in the journal"),
                        );
                        if let (Some(namespace), Some(children), Some(row)) = (
                            name,
                            tool["tools"].as_array(),
                            self.categories.get_mut(category),
                        ) {
                            for child in children.iter().filter_map(|tool| tool["name"].as_str()) {
                                row.sources.push(Source {
                                    name: crate::label(&format!("{namespace}.{child}"), 160),
                                    tokens: None,
                                    reason: Some("Included in the namespace schema".into()),
                                });
                            }
                        }
                    }
                }
            }
            Some("message") => {
                let role = payload["role"].as_str().unwrap_or_default();
                if role == "assistant" {
                    self.first_response = true;
                }
                if matches!(role, "user" | "developer" | "system")
                    && let Some(blocks) = payload["content"].as_array()
                {
                    for text in blocks.iter().filter_map(|block| block["text"].as_str()) {
                        self.message(role, text, installed);
                    }
                }
            }
            Some("reasoning" | "function_call" | "custom_tool_call" | "mcp_tool_call") => {
                self.first_response = true;
            }
            _ => {}
        }
        Ok(())
    }
}

fn tag<'a>(text: &'a str, start: &str, end: &str) -> Option<(&'a str, &'a str, &'a str)> {
    let (before, rest) = text.split_once(start)?;
    let (body, after) = rest.split_once(end)?;
    Some((before, body, after))
}

fn instructions(text: &str) -> Option<&str> {
    let text = text.trim_start();
    let header = text.lines().next()?;
    if header == "# AGENTS.md instructions"
        || header.starts_with("# AGENTS.md instructions for ")
        || text.starts_with("<INSTRUCTIONS>")
    {
        tag(text, "<INSTRUCTIONS>", "</INSTRUCTIONS>").map(|(_, body, _)| body)
    } else {
        None
    }
}

fn skill_source(line: &str) -> Option<Source> {
    let (name, details) = line.trim_start().strip_prefix("- ")?.split_once(": ")?;
    if name.len() > 100
        || name.is_empty()
        || !name
            .bytes()
            .all(|ch| ch.is_ascii_alphanumeric() || b"_-:.".contains(&ch))
    {
        return None;
    }
    let path = details
        .rsplit_once("(file: ")
        .and_then(|(_, path)| path.strip_suffix(')'))
        .filter(|path| path.ends_with("/SKILL.md"))
        .and_then(|path| metadata(Some(path)));
    let reason = path.map_or_else(
        || "Description visible at startup".into(),
        |path| format!("Description visible at startup · {path}"),
    );
    Some(Source {
        name: name.to_owned(),
        tokens: Some(estimate_text(line, o200k_base_singleton())),
        reason: Some(reason),
    })
}

pub fn from_journal(
    session: &Session,
    first: &Request,
    installed: Option<&str>,
) -> Result<Option<SessionSample>> {
    let mut startup = Startup::default();
    journal::scan(&session.path, session.stamp, 0, first.offset, |_, line| {
        let Ok(frame) = Frame::read(line) else {
            startup.saw_frame = true;
            startup.fresh = false;
            return Ok(());
        };
        let first_frame = !std::mem::replace(&mut startup.saw_frame, true);
        if frame.kind == "compacted" {
            startup.fresh = false;
        }
        let Some(payload) = frame.payload else {
            return Ok(());
        };
        let Ok(payload) = serde_json::from_str::<Value>(payload.get()) else {
            return Ok(());
        };
        match frame.kind {
            "session_meta" => {
                startup.fresh = first_frame
                    && payload["source"]["subagent"].is_null()
                    && [
                        "parent_thread_id",
                        "forked_from_id",
                        "subagent_history_start_ordinal",
                    ]
                    .iter()
                    .all(|key| payload[*key].is_null());
                startup.client_version = metadata(payload["cli_version"].as_str());
                startup.originator = metadata(payload["originator"].as_str());
                startup.provider = metadata(payload["model_provider"].as_str());
                startup.workspace = payload["cwd"].as_str().map(|cwd| crate::label(cwd, 4096));
                startup.record_settings(
                    &payload,
                    &[
                        "originator",
                        "model_provider",
                        "source",
                        "history_mode",
                        "runtime_workspace_roots",
                    ],
                );
                if let Some(base) = payload["base_instructions"].as_str() {
                    startup.add(
                        "System prompt",
                        base,
                        Some("Recorded base instructions"),
                        None,
                    );
                }
            }
            "turn_context" => {
                startup.turn_contexts += 1;
                if startup.first_response {
                    return Ok(());
                }
                startup.model = metadata(payload["model"].as_str());
                startup.effort = metadata(payload["effort"].as_str());
                startup.approval_policy = metadata(payload["approval_policy"].as_str());
                startup.sandbox = metadata(payload["sandbox_policy"]["type"].as_str());
                startup.record_settings(
                    &payload,
                    &[
                        "approval_policy",
                        "sandbox_policy",
                        "permission_profile",
                        "file_system_sandbox_policy",
                        "approvals_reviewer",
                    ],
                );
                startup.record_settings(&payload["collaboration_mode"], &["mode"]);
                if let Some(cwd) = payload["cwd"].as_str() {
                    startup.workspace = Some(crate::label(cwd, 4096));
                }
            }
            "event_msg" if payload["type"].as_str() == Some("task_started") => {
                startup.started_turns += 1;
                if !startup.first_response {
                    startup.capacity = payload["model_context_window"].as_i64().filter(|n| *n > 0);
                }
            }
            "event_msg" if payload["type"].as_str() == Some("user_message") => {
                let attachments = ["images", "local_images", "text_elements"]
                    .iter()
                    .any(|key| {
                        payload[*key]
                            .as_array()
                            .is_some_and(|items| !items.is_empty())
                    });
                startup
                    .submitted
                    .record(plain_hi(payload["message"].as_str()) && !attachments);
            }
            "event_msg"
                if matches!(
                    payload["type"].as_str(),
                    Some("context_compacted" | "thread_rolled_back")
                ) =>
            {
                startup.fresh = false;
            }
            "response_item" => {
                if let Some(mut blocks) = codex_user_blocks(&payload)
                    && let Some(first) = blocks.next()
                {
                    startup.fresh &= !startup.first_response;
                    startup.opening.record(
                        first["type"] == "input_text"
                            && plain_hi(first["text"].as_str())
                            && blocks.next().is_none(),
                    );
                }
                if !startup.first_response {
                    startup.item(&payload, installed)?;
                }
            }
            _ => {}
        }
        Ok(())
    })?;
    if startup
        .categories
        .keys()
        .all(|category| *category == "Opening messages")
    {
        return Ok(None);
    }
    let origin = startup.originator.as_deref().unwrap_or("Codex session");
    let launch = std::iter::once(origin)
        .chain(startup.provider.as_deref())
        .chain(startup.approval_policy.as_deref())
        .chain(startup.sandbox.as_deref())
        .collect::<Vec<_>>()
        .join(" · ");
    let model = metadata(first.model.as_deref()).or(startup.model);
    let setup_complete = model.is_some()
        && startup.client_version.is_some()
        && startup
            .workspace
            .as_ref()
            .is_some_and(|workspace| !workspace.is_empty())
        && startup.originator.is_some()
        && startup.provider.is_some()
        && startup.approval_policy.is_some()
        && startup.sandbox.is_some()
        && startup.effort.is_some()
        && startup.capacity.is_some();
    // Rollouts can contain replayed turns before their first usable usage record.
    let cold_start = startup.fresh
        && startup.started_turns <= 1
        && startup.turn_contexts <= 1
        && startup.opening != Probe::Repeated
        && startup.submitted != Probe::Repeated
        && (startup.opening != Probe::Missing || startup.submitted != Probe::Missing);
    let control = cold_start
        && startup.opening == Probe::Hi
        && matches!(startup.submitted, Probe::Hi | Probe::Missing);
    let snapshot = Snapshot {
        client: Client::Codex,
        model: model.unwrap_or_else(|| "Unknown model".into()),
        client_version: startup.client_version,
        harness_version: startup.harness_version,
        kernel_version: None,
        workspace: startup
            .workspace
            .unwrap_or_else(|| "Unknown workspace".into()),
        launch,
        effort: startup.effort,
        measured_at: first.at.or(session.started),
        session: Some(session.key.clone()),
        reported: first.usage.input,
        capacity: startup.capacity,
        method: Method::CodexJournal,
        categories: startup.categories.into_values().collect(),
        control,
        // Include observed launch settings without storing their raw values.
        launch_fingerprint: setup_complete.then(|| launch_fingerprint(startup.settings.into())),
    };
    Ok(Some(SessionSample {
        snapshot,
        cold_start,
    }))
}
