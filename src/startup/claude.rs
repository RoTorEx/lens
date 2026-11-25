use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use chrono::Utc;
use serde_json::{Value, json};

use super::{
    Category, Method, Snapshot, Source, core_instructions, instruction_version, launch_fingerprint,
    metadata,
};
use crate::journal::Client;

const CAPTURE_ARGS: &[&str] = &[
    "--print",
    "--no-session-persistence",
    "--verbose",
    "--input-format",
    "stream-json",
    "--output-format",
    "stream-json",
    "--max-turns",
    "1",
    "--effort",
    "medium",
    "--permission-mode",
    "dontAsk",
    "--permission-prompts",
    "none",
    "--setting-sources",
    "user,project,local",
];

pub fn capture(
    directory: &Path,
    model: Option<&str>,
    workspace: Option<&Path>,
) -> Result<Snapshot> {
    let requested = workspace
        .map(Path::canonicalize)
        .transpose()
        .context("resolve the requested workspace")?;
    let temporary = requested
        .is_none()
        .then(|| tempfile::Builder::new().prefix("lens-startup-").tempdir())
        .transpose()?;
    let cwd = requested
        .as_deref()
        .or_else(|| temporary.as_ref().map(|dir| dir.path()))
        .context("find the Claude measurement workspace")?;
    ensure!(
        cwd.is_dir(),
        "the measurement workspace must be a directory"
    );
    check_subscription(cwd)?;
    let version = Command::new("claude")
        .arg("--version")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .context("run Claude Code from PATH")?;
    ensure!(
        version.status.success(),
        "Claude Code did not report its version"
    );
    let version = metadata(Some(&String::from_utf8_lossy(&version.stdout)));
    let mut command = Command::new("claude");
    command.current_dir(cwd).args(CAPTURE_ARGS);
    if let Some(model) = model {
        command.arg("--model").arg(model);
    }
    let mut wire = Wire::start(&mut command)?;
    wire.send(&json!({
        "type": "control_request", "request_id": "initialize",
        "request": { "subtype": "initialize", "hooks": {
            "PreToolUse": [{ "hookCallbackIds": ["lens-deny-tool"] }]
        } }
    }))?;
    wire.control("initialize")?;
    wire.send(&json!({
        "type": "control_request", "request_id": "context",
        "request": { "subtype": "get_context_usage", "detail": "full" }
    }))?;
    let context = wire.control("context")?;
    let model =
        metadata(context["model"].as_str()).context("Claude context did not identify its model")?;
    let measured_at = Some(Utc::now().timestamp_millis());
    wire.send(&json!({
        "type": "user", "message": { "role": "user", "content": "hi" },
        "parent_tool_use_id": null, "session_id": ""
    }))?;
    let reported = wire.first_input(&model)?;
    let categories = categories(&context)?;
    let capacity = count(&context["maxTokens"]).filter(|n| *n > 0);
    let setup_complete = version.is_some() && capacity.is_some();
    Ok(Snapshot {
        client: Client::Claude,
        model,
        client_version: version,
        harness_version: harness_version(directory, &context),
        kernel_version: requested
            .as_ref()
            .and_then(|path| std::fs::read_to_string(path.join(".vibe/kernel/VERSION")).ok())
            .and_then(|version| metadata(Some(&version))),
        workspace: requested.as_ref().map_or_else(
            || "Clean workspace".into(),
            |path| crate::label(&path.to_string_lossy(), 4096),
        ),
        launch: "Claude print · dontAsk · hi".into(),
        effort: Some("medium".into()),
        measured_at,
        session: None,
        reported,
        capacity,
        method: Method::ClaudeContext,
        categories,
        control: true,
        launch_fingerprint: setup_complete.then(|| {
            let root = directory
                .canonicalize()
                .unwrap_or_else(|_| directory.to_owned());
            launch_fingerprint(json!({
                "args": CAPTURE_ARGS,
                "config_root": root.to_string_lossy()
            }))
        }),
    })
}

fn check_subscription(cwd: &Path) -> Result<()> {
    let status = Command::new("claude")
        .current_dir(cwd)
        .args(["auth", "status", "--json"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .context("check Claude Code sign-in from PATH")?;
    let auth = serde_json::from_slice::<Value>(&status.stdout).unwrap_or_default();
    ensure!(
        status.status.success() && subscribed(&auth),
        "Claude startup capture requires an active claude.ai subscription. Check Claude Code with `claude auth status`"
    );
    Ok(())
}

fn subscribed(auth: &Value) -> bool {
    auth["loggedIn"].as_bool() == Some(true)
        && auth["authMethod"].as_str() == Some("claude.ai")
        && auth["apiProvider"].as_str() == Some("firstParty")
        && auth["subscriptionType"]
            .as_str()
            .is_some_and(|plan| !plan.trim().is_empty())
}

fn count(value: &Value) -> Option<i64> {
    value.as_i64().filter(|n| *n >= 0)
}

fn harness_version(directory: &Path, context: &Value) -> Option<String> {
    let installed = directory.join("CLAUDE.md");
    let files = context["memoryFiles"].as_array()?;
    if files.iter().any(|file| {
        file["path"]
            .as_str()
            .is_some_and(|name| Path::new(name) == installed)
    }) {
        core_instructions(directory, Client::Claude).and_then(|text| instruction_version(&text))
    } else {
        None
    }
}

fn categories(context: &Value) -> Result<Vec<Category>> {
    let categories = context["categories"]
        .as_array()
        .context("Claude returned no context categories")?;
    let mut rows = Vec::new();
    for category in categories {
        let kind = category["kind"].as_str();
        let Some(name) = category["name"].as_str() else {
            continue;
        };
        if matches!(kind, Some("free" | "buffer"))
            || matches!(name, "Free space" | "Autocompact buffer")
        {
            continue;
        }
        let Some(tokens) = count(&category["tokens"]) else {
            continue;
        };
        let deferred = kind == Some("deferred") || name.ends_with(" (deferred)");
        let name = name.strip_suffix(" (deferred)").unwrap_or(name);
        let (name, sources) = match name {
            "Memory files" => (
                "Instructions",
                sources(
                    &context["memoryFiles"],
                    "path",
                    "type",
                    "Loaded at startup",
                    deferred,
                ),
            ),
            "Skills" => (
                "Skills",
                sources(
                    &context["skills"]["skillFrontmatter"],
                    "name",
                    "source",
                    "Skill description",
                    deferred,
                ),
            ),
            "MCP tools" => (
                "MCP tools",
                sources(
                    &context["mcpTools"],
                    "name",
                    "server",
                    "Tool schema",
                    deferred,
                ),
            ),
            "MCP server instructions" => (
                name,
                sources(
                    &context["mcpInstructions"],
                    "serverName",
                    "server",
                    "Server instructions",
                    deferred,
                ),
            ),
            "Messages" => ("Opening messages", Vec::new()),
            _ => (name, Vec::new()),
        };
        rows.push(Category {
            name: crate::label(name, 72),
            tokens,
            deferred,
            sources,
        });
    }
    ensure!(
        !rows.is_empty(),
        "Claude returned an empty startup breakdown"
    );
    Ok(rows)
}

fn sources(entries: &Value, name: &str, origin: &str, reason: &str, deferred: bool) -> Vec<Source> {
    entries
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let is_deferred = entry["isDeferred"]
                .as_bool()
                .or(entry["deferred"].as_bool())
                .unwrap_or(false);
            if is_deferred != deferred {
                return None;
            }
            let display = metadata(entry[name].as_str().or(entry["name"].as_str()))?;
            let mut reason = metadata(entry[origin].as_str()).map_or_else(
                || reason.to_owned(),
                |origin| format!("{origin} · {reason}"),
            );
            if name != "path"
                && let Some(path) = metadata(entry["path"].as_str())
            {
                reason.push_str(" · ");
                reason.push_str(&path);
            }
            Some(Source {
                name: display,
                tokens: count(&entry["tokens"]),
                reason: Some(reason),
            })
        })
        .collect()
}

struct Wire {
    child: Child,
    input: ChildStdin,
    output: Receiver<std::io::Result<String>>,
    deadline: Instant,
}

impl Wire {
    fn start(command: &mut Command) -> Result<Self> {
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .context("start the Claude control session")?;
        let input = child.stdin.take().context("open Claude stdin")?;
        let stdout = child.stdout.take().context("open Claude stdout")?;
        let (send, output) = mpsc::sync_channel(32);
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                if send.send(line).is_err() {
                    break;
                }
            }
        });
        Ok(Self {
            child,
            input,
            output,
            deadline: Instant::now() + Duration::from_secs(75),
        })
    }

    fn send(&mut self, frame: &Value) -> Result<()> {
        serde_json::to_writer(&mut self.input, frame)?;
        self.input.write_all(b"\n")?;
        Ok(self.input.flush()?)
    }

    fn next(&mut self) -> Result<Value> {
        loop {
            let remaining = self.deadline.saturating_duration_since(Instant::now());
            let line = match self.output.recv_timeout(remaining) {
                Ok(line) => line.context("read Claude control output")?,
                Err(RecvTimeoutError::Timeout) => bail!("timed out measuring Claude startup"),
                Err(RecvTimeoutError::Disconnected) => {
                    bail!("Claude exited before completing the startup measure")
                }
            };
            let Ok(frame) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if frame["type"].as_str() != Some("control_request") {
                return Ok(frame);
            }
            let request_id = frame["request_id"]
                .as_str()
                .context("Claude control request has no ID")?;
            let response = if frame["request"]["subtype"].as_str() == Some("hook_callback") {
                json!({ "decision": "block", "reason": "Lens startup measurement runs without tool calls." })
            } else {
                json!({ "behavior": "deny", "message": "Lens startup measurement runs without tool calls." })
            };
            self.send(&json!({
                "type": "control_response",
                "response": { "subtype": "success", "request_id": request_id, "response": response }
            }))?;
        }
    }

    fn control(&mut self, id: &str) -> Result<Value> {
        loop {
            let mut frame = self.next()?;
            if frame["type"].as_str() == Some("control_response")
                && frame["response"]["request_id"].as_str() == Some(id)
            {
                let response = &mut frame["response"];
                ensure!(
                    response["subtype"].as_str() == Some("success"),
                    "Claude rejected the {id} request"
                );
                return Ok(response["response"].take());
            }
        }
    }

    fn first_input(&mut self, model: &str) -> Result<i64> {
        let mut first = None;
        loop {
            let frame = self.next()?;
            match frame["type"].as_str() {
                Some("assistant") if first.is_none() && frame["parent_tool_use_id"].is_null() => {
                    let message = &frame["message"];
                    let usage = &message["usage"];
                    if let Some(total) = count(&usage["input_tokens"])
                        .and_then(|input| {
                            input.checked_add(count(&usage["cache_read_input_tokens"]).unwrap_or(0))
                        })
                        .and_then(|input| {
                            input.checked_add(
                                count(&usage["cache_creation_input_tokens"]).unwrap_or(0),
                            )
                        })
                        .filter(|total| *total > 0)
                    {
                        ensure!(
                            message["model"].as_str() == Some(model),
                            "Claude changed model during the startup measure"
                        );
                        first = Some(total);
                    }
                }
                Some("result") => {
                    ensure!(
                        frame["is_error"].as_bool() == Some(false),
                        "Claude could not complete the control request"
                    );
                    return first
                        .context("Claude did not report input usage for the control request");
                }
                _ => {}
            }
        }
    }
}

impl Drop for Wire {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_control_requires_native_subscription_authentication() {
        let auth = json!({
            "loggedIn": true,
            "authMethod": "claude.ai",
            "apiProvider": "firstParty",
            "subscriptionType": "team",
        });
        assert!(subscribed(&auth));
        for (field, value) in [
            ("loggedIn", json!(false)),
            ("authMethod", json!("api_key")),
            ("apiProvider", json!("bedrock")),
            ("subscriptionType", Value::Null),
        ] {
            let mut other = auth.clone();
            other[field] = value;
            assert!(!subscribed(&other), "unexpected subscription with {field}");
        }
    }

    #[test]
    fn reads_used_and_deferred_claude_categories_and_their_sources() {
        let payload = json!({
            "categories": [
                {"name":"Memory files","tokens":596,"kind":"used"},
                {"name":"System tools (deferred)","tokens":900,"kind":"deferred"},
                {"name":"Autocompact buffer","tokens":33000,"kind":"buffer"},
                {"name":"Free space","tokens":100000,"kind":"free"},
                {"name":"MCP tools (deferred)","tokens":290,"kind":"deferred"}
            ],
            "memoryFiles":[{"path":"CLAUDE.md","type":"Project","tokens":596}],
            "mcpTools":[{"name":"mcp__fixture__read","server":"fixture","tokens":290,"isDeferred":true}]
        });
        let parsed = categories(&payload).unwrap();
        assert_eq!(parsed.len(), 3);
        assert_eq!(parsed[0].name, "Instructions");
        assert_eq!(
            parsed[0].sources[0].reason.as_deref(),
            Some("Project · Loaded at startup")
        );
        assert!(parsed[1].deferred);
        assert!(parsed[2].deferred);
        assert_eq!(parsed[2].sources[0].name, "mcp__fixture__read");
    }
}
