use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

use rusqlite::Connection;
use serde_json::{Value, json};

static NEXT_DIR: AtomicUsize = AtomicUsize::new(0);

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "lens-test-{}-{}",
            std::process::id(),
            NEXT_DIR.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        Self(root)
    }

    fn journal(&self, relative: &str, lines: &[Value]) -> PathBuf {
        let path = self.0.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            &path,
            lines
                .iter()
                .map(|line| format!("{line}\n"))
                .collect::<String>(),
        )
        .unwrap();
        path
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_lens"))
            .env("HOME", &self.0)
            .env_remove("CLAUDE_CONFIG_DIR")
            .env_remove("CODEX_HOME")
            .args(args)
            .output()
            .unwrap()
    }

    fn output(&self, args: &[&str]) -> String {
        let output = self.run(args);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap()
    }

    fn index(&self) -> Connection {
        Connection::open(self.0.join(".toolbelt/lens/index.sqlite3")).unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn codex(kind: &str, payload: Value) -> Value {
    json!({"type": kind, "timestamp":"2026-07-20T12:00:01Z", "payload":payload})
}

fn codex_usage(total: i64, input: i64) -> Value {
    codex(
        "event_msg",
        json!({"type":"token_count", "info": {
            "total_token_usage": {"input_tokens":total, "output_tokens":6, "total_tokens":total + 6},
            "last_token_usage": {"input_tokens":input, "cached_input_tokens":5, "output_tokens":3}
        }}),
    )
}

fn claude_usage(request: &str, input: i64, output: i64) -> Value {
    json!({
        "type":"assistant", "timestamp":"2026-07-20T12:00:00Z",
        "cwd":"/fixtures/alpha", "requestId":request,
        "message":{
            "id":request, "model":"claude-fixture",
            "usage":{"input_tokens":input, "cache_read_input_tokens":5,
                "cache_creation_input_tokens":10, "output_tokens":output},
            "content":[{"type":"text","text":"fixture prompt text"}]
        }
    })
}

#[test]
fn version_and_update_help_work_without_opening_the_index() {
    let fixture = Fixture::new();
    let version = format!("lens {}\n", env!("CARGO_PKG_VERSION"));
    assert_eq!(fixture.output(&["--version"]), version);
    assert_eq!(fixture.output(&["version"]), version);
    assert!(fixture.output(&["update", "--help"]).contains("--force"));
    assert!(!fixture.0.join(".toolbelt").exists());
}

#[test]
fn reports_provider_counts_and_links_outputs_to_later_requests() {
    let fixture = Fixture::new();
    fixture.journal(
        ".codex/sessions/2026/07/20/rollout-demo-12345678-9012-3456-7890-123456789012.jsonl",
        &[
            codex("session_meta", json!({"cwd":"/fixtures/beta"})),
            codex("turn_context", json!({"model":"codex-fixture"})),
            codex_usage(20, 20),
            codex(
                "response_item",
                json!({
                    "type":"function_call","name":"exec_command","call_id":"one",
                    "arguments":"{\"cmd\":\"npm test --password=fixture-secret\"}"
                }),
            ),
            codex(
                "response_item",
                json!({
                    "type":"function_call_output","call_id":"one",
                    "output":[{"type":"input_text","text":"Hello world"}]
                }),
            ),
            codex_usage(45, 25),
            codex_usage(45, 25),
            codex_usage(105, 60),
            codex("compacted", json!({})),
            codex("event_msg", json!({"type":"context_compacted"})),
            codex_usage(120, 15),
        ],
    );
    fixture.journal(
        ".claude/projects/demo/abcd.jsonl",
        &[
            claude_usage("initial", 20, 1),
            claude_usage("initial", 20, 7),
        ],
    );

    let alternate = fixture.0.join("verification.sqlite3");
    let all = fixture.output(&["--db", alternate.to_str().unwrap(), "list", "--all"]);
    assert!(all.contains("beta") && all.contains("alpha"));
    assert!(all.find("beta").unwrap() < all.find("alpha").unwrap());

    let detail = fixture.output(&["show", "123456789012"]);
    assert!(detail.contains("exec_command · npm test"));
    assert!(detail.contains("~       2"));
    assert!(!detail.contains("fixture-secret"));
    assert_eq!(detail.matches("[context compacted]").count(), 1);
    let conn = fixture.index();
    let mut stmt = conn
        .prepare("SELECT input, cached, output FROM requests ORDER BY session, offset")
        .unwrap();
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })
        .unwrap();
    let counts = rows.collect::<rusqlite::Result<Vec<_>>>().unwrap();
    assert_eq!(
        counts,
        [(35, 5, 7), (20, 5, 3), (25, 5, 3), (60, 5, 3), (15, 5, 3)]
    );
    let requests: Vec<_> = detail
        .lines()
        .filter(|line| {
            line.split_whitespace()
                .next()
                .is_some_and(|num| num.parse::<u32>().is_ok())
                && !line.contains("journal")
        })
        .collect();
    assert_eq!(requests.len(), 4);
    let matched = detail
        .lines()
        .position(|line| line.starts_with("      ~") && line.contains("exec_command"))
        .unwrap();
    assert!(
        detail
            .lines()
            .nth(matched - 1)
            .unwrap()
            .trim_start()
            .starts_with("3 ")
    );
}

#[test]
fn a_codex_script_names_its_tools_and_keeps_one_estimate_for_the_result() {
    let fixture = Fixture::new();
    let script = r#"
        const example = "tools.fixture_example()";
        // tools.commented_out()
        await tools.exec_command({cmd: 'git status --token=fixture-secret'});
        await tools.mcp__codex_apps__linear_get_issue({id: 'fixture-id'});
    "#;
    let call = codex(
        "response_item",
        json!({"type":"custom_tool_call", "name":"exec", "call_id":"script", "input":script}),
    );
    fixture.journal(
        ".codex/sessions/rollout-demo-12345678-9012-3456-7890-123456789012.jsonl",
        &[
            codex("session_meta", json!({"cwd":"/fixtures/beta"})),
            call.clone(),
            call,
            codex(
                "response_item",
                json!({
                    "type":"custom_tool_call_output", "call_id":"script",
                    "output":[{"type":"input_text","text":"Hello world"}]
                }),
            ),
            codex_usage(20, 20),
            codex_usage(45, 25),
        ],
    );

    let detail = fixture.output(&["show", "123456789012"]);
    let summary = detail
        .lines()
        .find(|line| line.contains("#1 → #2"))
        .unwrap();
    assert!(summary.contains("~       2  exec ↳ git status, linear_get_issue"));
    assert!(detail.contains("Called  exec ↳ git status, linear_get_issue"));
    assert!(detail.contains("combined estimate"));
    assert!(!detail.contains("×2"));
    assert!(!detail.contains("fixture-secret"));
    assert!(!detail.contains("fixture-id"));
    assert!(!detail.contains("fixture_example"));
    assert!(!detail.contains("commented_out"));
}

#[test]
fn pending_line_is_indexed_once_after_the_next_refresh() {
    let fixture = Fixture::new();
    let path = fixture.journal(
        ".claude/projects/demo/abcd.jsonl",
        &[claude_usage("first", 10, 1)],
    );
    append(&path, &claude_usage("second", 15, 2).to_string());
    assert_eq!(indexed_count(&fixture), 1);
    append(&path, "\n");
    assert_eq!(indexed_count(&fixture), 2);
    assert_eq!(indexed_count(&fixture), 2);
    fs::write(&path, format!("{}\n", claude_usage("replacement", 30, 3))).unwrap();
    assert_eq!(indexed_count(&fixture), 1);
}

fn append(path: &Path, data: &str) {
    OpenOptions::new()
        .append(true)
        .open(path)
        .unwrap()
        .write_all(data.as_bytes())
        .unwrap();
}

fn indexed_count(fixture: &Fixture) -> i64 {
    fixture.output(&["--all"]);
    fixture
        .index()
        .query_row("SELECT count(*) FROM requests", [], |r| r.get(0))
        .unwrap()
}
