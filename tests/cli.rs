use std::fs::{self, FileTimes, OpenOptions};
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

use rusqlite::Connection;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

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

    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_lens"));
        command
            .env("HOME", &self.0)
            .env_remove("CLAUDE_CONFIG_DIR")
            .env_remove("CODEX_HOME")
            .env_remove("QWEN_HOME")
            .env_remove("QWEN_RUNTIME_DIR")
            .env_remove("KIMI_CODE_HOME")
            .env_remove("GEMINI_CLI_HOME");
        command
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command().args(args).output().unwrap()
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
fn session_time_joins_retained_hooks_and_checks_by_session() {
    let fixture = Fixture::new();
    let id = "12345678-9012-3456-7890-123456789034";
    let key = format!("{:x}", Sha256::digest(id.as_bytes()));
    let key = &key[..32];
    let completed = |command: &str, exit_code, at: &str| {
        let mut record = codex(
            "event_msg",
            json!({"type":"item_completed","item":{
                "type":"CommandExecution","command":["/bin/zsh","-lc", command],
                "status":"completed","exit_code":exit_code,"aggregated_output":"unpublished diagnostic"
            }}),
        );
        record["timestamp"] = json!(at);
        record
    };
    fixture.journal(
        &format!(".codex/sessions/rollout-fixture-{id}.jsonl"),
        &[
            codex("session_meta", json!({"cwd":"/fixtures/beta"})),
            codex("turn_context", json!({"model":"fixture"})),
            codex_usage(20, 20),
            completed(
                "make check VIBE_BUILD_DIR='/tmp/fixture build'",
                2,
                "2026-07-20T12:00:03Z",
            ),
            completed("cargo clippy && true", 0, "2026-07-20T12:00:04Z"),
        ],
    );
    let current = fixture.journal(
        ".local/state/agent-harness/events.jsonl",
        &[
            json!({"at":"2026-07-20T12:00:02Z","client":"codex","session":key,
                "event":"guide_loaded","guide":"guides/checks.md"}),
            json!({"at":"2026-07-20T12:00:05Z","client":"claude","session":key,
                "event":"guide_loaded","guide":"guides/another-client.md"}),
            json!({"at":"2026-07-20T12:00:05Z","client":"codex","session":"another-session",
                "event":"guide_loaded","guide":"guides/another-session.md"}),
        ],
    );
    let previous = fixture.journal(
        ".local/state/agent-harness/events.jsonl.1",
        &[json!({"at":"2026-07-20T11:59:59Z","client":"codex","session":key,
            "event":"harness_check","status":"drift","installed":"2026-07-19.1","snapshot":"2026-07-20.1"})],
    );
    let mut current_file = OpenOptions::new().append(true).open(&current).unwrap();
    write!(current_file, "{{\"client\":\"codex\",\"session\":\"{key}\"").unwrap();
    for path in [current, previous] {
        fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
    }

    let report = fixture.output(&["time", id]);
    assert!(report.contains("Last model request"));
    assert!(report.contains("2 observed · local hook log incomplete"));
    let activity = report.split_once("Session timeline").unwrap().1;
    let labels = [
        "Harness rules · drift · installed 2026-07-19.1 · snapshot 2026-07-20.1",
        "Request #1",
        "Guide read · guides/checks.md",
        "make check · exit 2 · failed",
        "Shell command · exit 0",
    ];
    let positions: Vec<_> = labels
        .iter()
        .map(|label| activity.find(label).unwrap())
        .collect();
    assert!(positions.windows(2).all(|pair| pair[0] < pair[1]));
    for absent in [
        "unpublished diagnostic",
        "fixture build",
        "another-client",
        "another-session",
        "cargo clippy",
        key,
    ] {
        assert!(!report.contains(absent), "{absent}");
    }
}

#[test]
fn claude_request_evidence_uses_references_and_exposes_missing_message_bodies() {
    let fixture = Fixture::new();
    let sample = |provider_id, snapshot, tokens| {
        let mut usage = claude_usage(provider_id, tokens, 5);
        usage["requestRef"] = json!(snapshot);
        usage
    };
    let hash = |value: &Value| format!("{:x}", Sha256::digest(serde_json::to_vec(value).unwrap()));
    let shape = json!({"system": [], "tools": []});
    let prompt = json!({"role":"user","content":"original prompt"});
    let image = json!({
        "type":"image",
        "source":{"type":"base64","media_type":"image/png","data":"private-image-data"}
    });
    let document = json!({
        "type":"document",
        "source":{"type":"base64","media_type":"application/pdf","data":"private-pdf-data"}
    });
    let answer = json!({"role":"assistant","content":[
        {"type":"thinking","thinking":"opaque"},
        {"type":"future_block"},
        {"type":"text","text":"private result text"}
    ]});
    let calls = json!({"role":"assistant","content":[
        {"type":"tool_use","id":"picture","name":"Read","input":{"file_path":"screen.png"}},
        {"type":"tool_use","id":"pdf","name":"Read","input":{"file_path":"guide.pdf"}}
    ]});
    let results = json!({"role":"user","content":[
        {"type":"tool_result","tool_use_id":"picture","content":[image]},
        {"type":"tool_result","tool_use_id":"pdf","content":[document]},
        image
    ]});
    let late = json!({"role":"user","content":"after the selected request"});
    let damaged = hash(&json!({"role":"user","content":"the recorded body"}));
    fixture.journal(
        ".claude/projects/demo/ca11ed.jsonl",
        &[
            json!({"type":"api-request-shape","shapeHash":hash(&shape),"shape":shape}),
            json!({"type":"api-request-blob","hash":hash(&prompt),"message":prompt}),
            json!({"type":"api-request","id":"snap-1","keep":0,"tail":[hash(&prompt)],
                "shapeHash":hash(&shape),"querySource":"repl"}),
            sample("provider-1", "snap-1", 100),
            json!({"type":"assistant","message":calls}),
            json!({"type":"user","message":results}),
            json!({"type":"api-request-blob","hash":hash(&answer),"message":answer}),
            json!({"type":"api-request-blob","hash":hash(&results),"message":results}),
            json!({"type":"api-request-blob","hash":damaged,"message":{"role":"user","content":"different body"}}),
            json!({"type":"api-request","id":"snap-2","base":"snap-1","keep":1,
                "tail":[hash(&answer),hash(&results),hash(&late),damaged],"shapeHash":hash(&shape),"querySource":"repl"}),
            json!({"type":"api-request-blob","hash":hash(&late),"sessionId":"another-session","message":late}),
            sample("provider-2", "snap-2", 120),
            json!({"type":"api-request-blob","hash":hash(&late),"message":late}),
            json!({"type":"api-request","id":"snap-3","keep":0,"tail":[hash(&late)],
                "shapeHash":hash(&shape),"querySource":"background"}),
            sample("provider-3", "snap-3", 130),
            json!({"type":"api-request","id":"snap-4","base":"snap-3","keep":2,"tail":[],
                "shapeHash":hash(&shape),"querySource":"background"}),
            sample("provider-4", "snap-4", 140),
        ],
    );
    let report = fixture.output(&["show", "ca11ed", "--request", "2"]);
    assert!(report.contains("Claude request snapshots"));
    assert!(report.contains("Same recorded shape"));
    assert!(report.contains("1 → 5"));
    assert!(report.contains("Assistant text"));
    assert!(report.lines().any(|line| {
        line.starts_with("Attachments added")
            && line.ends_with("1 PDF · 2 PNG images · token counts unavailable")
    }));
    assert!(report.lines().any(|line| {
        line.starts_with("Thinking blocks") && line.ends_with("1 added · 0 removed")
    }));
    assert!(report.contains("Read · screen.png · 1 PNG image"));
    assert!(report.contains("Read · guide.pdf · 1 PDF"));
    assert!(!report.contains("text unavailable"));
    assert!(!report.contains("private-image-data"));
    assert!(!report.contains("private-pdf-data"));
    assert!(
        report
            .lines()
            .any(|line| line.starts_with("Changed messages missing") && line.ends_with(" 2"))
    );
    assert!(
        report
            .lines()
            .any(|line| line.starts_with("Opaque or partial blocks") && line.ends_with(" 1"))
    );
    assert!(!report.contains("User-role text"));
    assert!(!report.contains("private result text"));
    let source_change = fixture.output(&["show", "ca11ed", "--request", "3"]);
    assert!(source_change.contains("request source changed"));
    assert!(!source_change.contains("Remaining change"));
    assert!(!source_change.contains("After linked text"));
    let broken_base = fixture.output(&["show", "ca11ed", "--request", "4"]);
    assert!(broken_base.contains("incomplete request history"));
    assert!(!broken_base.contains("Remaining change"));
}

#[test]
fn codex_request_evidence_counts_typed_input_within_the_selected_interval() {
    let fixture = Fixture::new();
    let native_id = "12345678-9012-3456-7890-123456789034";
    let typed = |id, provenance| {
        codex(
            "response_item",
            json!({
                "type":"message","role":"user","id":id,
                "internal_chat_message_metadata_passthrough":{"content_item_metadata": provenance},
                "content":[{"type":"input_text","text":"private fixture content"}]
            }),
        )
    };
    fixture.journal(
        &format!(".codex/sessions/2026/07/20/rollout-demo-{native_id}.jsonl"),
        &[
            codex("turn_context", json!({"model":"codex-fixture"})),
            typed("before", json!([{"provenance":{"type":"skills"}}])),
            codex_usage(100, 100),
            typed("instructions", json!([{"provenance":{"type":"agents_md"}}])),
            typed("misaligned", json!([{"provenance":{"type":"tool"}}, null])),
            typed("untyped", json!([null])),
            codex_usage(220, 120),
            codex("compacted", json!({})),
            typed("after", json!([{"provenance":{"type":"user"}}])),
            codex_usage(280, 60),
        ],
    );
    let report = fixture.output(&["show", native_id, "--request", "2"]);
    assert!(report.contains("Codex journal provenance"));
    assert!(
        report
            .lines()
            .any(|line| line.starts_with("Workspace instructions") && line.contains('~'))
    );
    assert!(report.contains("Exact request membership is unavailable"));
    for excluded in [
        "private fixture content",
        "User input",
        "Skill context",
        "Tool instructions",
        "Remaining change",
    ] {
        assert!(!report.contains(excluded));
    }
    let boundary = fixture.output(&["show", native_id, "--request", "3"]);
    assert!(boundary.contains("context compacted"));
    assert!(!boundary.contains("User input"));
}

#[test]
fn profile_links_to_native_journal_roots_preserve_review_coverage() {
    use std::os::unix::fs::symlink;

    let fixture = Fixture::new();
    let home = &fixture.0;
    let profile = home.join("profile");
    fs::create_dir(&profile).unwrap();
    fixture.journal(
        ".claude/projects/demo/main.jsonl",
        &[claude_usage("one", 20, 2)],
    );
    fixture.journal(
        ".codex/sessions/rollout-demo-12345678-9012-3456-7890-123456789054.jsonl",
        &[codex_usage(100, 100)],
    );
    fixture.journal("other/hidden.jsonl", &[claude_usage("hidden", 30, 2)]);
    symlink(home.join("other"), home.join(".claude/projects/nested")).unwrap();
    symlink(home.join(".claude/projects"), profile.join("projects")).unwrap();
    symlink(home.join(".codex/sessions"), profile.join("sessions")).unwrap();
    let review = || {
        let output = fixture
            .command()
            .env("CLAUDE_CONFIG_DIR", &profile)
            .env("CODEX_HOME", &profile)
            .args(["review", "--until", "2026-07-21T00:00:00Z", "--json"])
            .output()
            .unwrap();
        assert!(output.status.success());
        serde_json::from_slice::<Value>(&output.stdout).unwrap()
    };
    let report = review();
    assert_eq!(report["clients"]["claude"]["journals"], 1);
    assert_eq!(report["clients"]["codex"]["journals"], 1);
    fs::remove_file(profile.join("projects")).unwrap();
    symlink(home.join("other"), profile.join("projects")).unwrap();
    assert!(review()["clients"]["claude"].is_null());
}

#[test]
fn weekly_review_uses_request_dates_and_the_cache_eligible_denominator() {
    let fixture = Fixture::new();
    let native_id = "12345678-9012-3456-7890-123456789054";
    let at = |mut entry: Value, timestamp| {
        entry["timestamp"] = json!(timestamp);
        entry
    };
    let start = "2026-07-20T12:00:00Z";
    let end = "2026-07-21T12:00:00Z";
    let warmup = codex(
        "event_msg",
        json!({
            "type":"token_count","info":{
                "total_token_usage":{"input_tokens":1,"output_tokens":6},
                "last_token_usage":{"input_tokens":0,"output_tokens":0}
            }
        }),
    );
    let mut missing_cache = codex_usage(2_500, 150);
    missing_cache["payload"]["info"]["last_token_usage"]
        .as_object_mut()
        .unwrap()
        .remove("cached_input_tokens");
    fixture.journal(
        &format!(".codex/sessions/2026/07/20/rollout-demo-{native_id}.jsonl"),
        &[
            at(
                codex("turn_context", json!({"model":"fixture"})),
                "2026-07-20T11:59:58Z",
            ),
            at(codex_usage(1, 1), "2026-07-20T11:59:59Z"),
            at(warmup, start),
            at(codex_usage(2_350, 100), start),
            at(missing_cache, "2026-07-20T12:00:01Z"),
            at(codex("compacted", json!({})), "2026-07-20T12:00:02Z"),
            at(codex_usage(162_500, 160_000), end),
            at(codex("compacted", json!({})), "2026-07-21T12:00:01Z"),
        ],
    );
    fixture.output(&["list", "--all"]);
    fixture
        .index()
        .execute(
            "INSERT INTO startup_baselines(snapshot) VALUES ('{\"old_schema\":true}')",
            [],
        )
        .unwrap();
    let raw = fixture.output(&["review", "--since", "1d", "--until", end, "--json"]);
    let report: Value = serde_json::from_str(&raw).unwrap();
    let stats = &report["clients"]["codex"];
    assert_eq!(stats["journals"], 1);
    assert_eq!(stats["usage"]["requests"], 2);
    assert_eq!(stats["usage"]["input_tokens"], 250);
    assert_eq!(stats["usage"]["cache_samples"], 1);
    assert_eq!(stats["usage"]["cache_read_tokens"], 5);
    assert_eq!(stats["usage"]["cache_eligible_input"], 100);
    assert_eq!(stats["by_model"]["fixture"]["requests"], 2);
    assert_eq!(stats["peak"]["request"], 4);
    assert_eq!(stats["compaction_markers"], 1);
    assert_eq!(report["growth_examples"][0]["reported_change"], 50);
    assert_eq!(report["empty_usage_samples_excluded"], 1);
    assert_eq!(report["unreadable_startup_baselines_in_index"], 1);
    assert_eq!(
        report["growth_examples"][0]["visible_tool_tokens"],
        Value::Null
    );
    assert_eq!(report["timing_status"], "missing");
    assert!(!fixture.0.join(".toolbelt/lens/index.sqlite3.time").exists());
}

#[test]
fn weekly_review_picks_an_eligible_rise_after_a_claude_source_change() {
    let fixture = Fixture::new();
    let mut entries = Vec::new();
    for (number, source, input) in [
        (1, "repl", 10_000),
        (2, "advisor", 20_000),
        (3, "advisor", 25_000),
    ] {
        let id = format!("r-{number}");
        entries.push(json!({"type":"api-request","id":id,"querySource":source,"keep":0,"tail":[]}));
        let mut usage = claude_usage(&id, input, 1);
        usage["requestRef"] = json!(id);
        entries.push(usage);
    }
    fixture.journal(".claude/projects/demo/55baba.jsonl", &entries);
    let raw = fixture.output(&[
        "review",
        "--since",
        "1d",
        "--until",
        "2026-07-20T13:00:00Z",
        "--json",
    ]);
    let review: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(review["growth_examples_skipped_source_boundary"], 1);
    assert_eq!(review["growth_examples"][0]["request"], 3);
    assert_eq!(review["growth_examples"][0]["reported_change"], 5_000);
}

#[test]
fn claude_aggregate_usage_separates_repeated_inputs_from_context_growth() {
    let fixture = Fixture::new();
    let mut repeated = claude_usage("repeated", 5, 6);
    let usage = &mut repeated["message"]["usage"];
    usage["cache_read_input_tokens"] = json!(200);
    usage["iterations"] = json!([
        {"type":"message","input_tokens":2,"cache_read_input_tokens":102,"output_tokens":2},
        {"type":"advisor_message","input_tokens":210,"output_tokens":1},
        {"type":"message","input_tokens":3,"cache_read_input_tokens":98,"cache_creation_input_tokens":10,"output_tokens":4}
    ]);
    let mut inconsistent = claude_usage("inconsistent", 180, 4);
    inconsistent["message"]["usage"]["iterations"] = usage["iterations"].clone();
    fixture.journal(
        ".claude/projects/demo/55abba.jsonl",
        &[
            claude_usage("first", 100, 4),
            repeated,
            inconsistent,
            claude_usage("last", 190, 4),
        ],
    );
    let selected = fixture.output(&["show", "55abba", "--request", "2"]);
    assert!(selected.contains("Reported input  215"));
    assert!(selected.contains("104 + 111"));
    assert!(!selected.contains("After linked text"));
    let next = fixture.output(&["show", "55abba", "--request", "3"]);
    assert!(next.contains("Previous iteration inputs"));
    let review: Value = serde_json::from_str(&fixture.output(&[
        "review",
        "--since",
        "1d",
        "--until",
        "2026-07-20T13:00:00Z",
        "--json",
    ]))
    .unwrap();
    assert_eq!(review["growth_examples_skipped_aggregate"], 1);
    assert_eq!(review["growth_examples"][0]["request"], 4);
    assert_eq!(review["clients"]["claude"]["peak"]["input_tokens"], 215);
}

#[test]
fn weekly_review_requires_retained_logs_for_a_decision_count() {
    let fixture = Fixture::new();
    fixture.output(&["time"]);
    let timing = fixture.0.join(".toolbelt/lens/index.sqlite3.time");
    assert!(!timing.exists());
    let launcher = fixture.0.join("claude");
    fs::create_dir(fixture.0.join(".claude")).unwrap();
    fs::write(
        fixture.0.join(".claude/CLAUDE.md"),
        "---\nversion: \"2026-12-02+123456789abc\"\n---\n",
    )
    .unwrap();
    fs::write(&launcher, "#!/bin/sh\nprintf '%s\\n' '0.0.0 fixture'\n").unwrap();
    fs::set_permissions(&launcher, fs::Permissions::from_mode(0o700)).unwrap();
    let recording = fixture
        .command()
        .env("PATH", &fixture.0)
        .env("CLAUDE_CODE_ENABLE_TELEMETRY", "0")
        .args(["record", "claude"])
        .output()
        .unwrap();
    assert!(
        recording.status.success(),
        "{}",
        String::from_utf8_lossy(&recording.stderr)
    );
    let database = Connection::open(timing).unwrap();
    let at = chrono::DateTime::parse_from_rfc3339("2026-07-20T12:00:00Z")
        .unwrap()
        .timestamp_millis();
    database
        .execute(
            "UPDATE time_runs SET started=?1,heartbeat=?1,capture=1,logs=1,spans=1 WHERE id=1",
            [at],
        )
        .unwrap();
    let event = json!({
        "session":"fixture","at":at,"end":at + 20,"elapsed":20,
        "kind":"Turn","label":"turn","origin":"Span"
    });
    database
        .execute(
            "INSERT INTO time_events(run,session,fingerprint,at,event)
         VALUES(1,'fixture','event',?1,?2)",
            rusqlite::params![at, event.to_string()],
        )
        .unwrap();
    let raw = fixture.output(&[
        "review",
        "--since",
        "1d",
        "--until",
        "2026-07-20T13:00:00Z",
        "--json",
    ]);
    let review: Value = serde_json::from_str(&raw).unwrap();
    let run = &review["recordings_started_in_period"][0];
    assert_eq!(run["harness"], "2026-12-02+123456789abc");
    assert_eq!(run["capture_enabled"], true);
    assert_eq!(run["events_in_period"], 1);
    assert_eq!(run["user_decisions_observed"], Value::Null);
}

#[test]
fn claude_launch_forms_preserve_native_arguments_and_record_the_session() {
    let fixture = Fixture::new();
    let launcher = fixture.0.join("claude");
    fs::write(
        &launcher,
        "#!/bin/sh\nif [ \"$1\" = --version ]; then echo 'claude 0.0.0'; else printf '%s\\n' \"$@\"; fi\n",
    )
    .unwrap();
    fs::set_permissions(&launcher, fs::Permissions::from_mode(0o700)).unwrap();

    let session = "12345678-9012-3456-7890-123456789012";
    let native_args = [
        "--session-id",
        session,
        "--model",
        "fixture",
        "Prompt with spaces",
    ];
    let separated_args = [
        "--help",
        "--db",
        "agent.sqlite3",
        "--session-id",
        session,
        "--",
        "Prompt with spaces",
        "",
    ];
    for (prefix, native_args) in [
        (&["claude"][..], &native_args[..]),
        (&["claude", "--"], &native_args),
        (&["record", "claude", "--"], &native_args),
        (&["--", "claude"], &separated_args),
        (&["--", launcher.to_str().unwrap()], &separated_args),
    ] {
        let output = fixture
            .command()
            .env("PATH", &fixture.0)
            .env("CLAUDE_CODE_ENABLE_TELEMETRY", "0")
            .args(prefix)
            .args(native_args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{:?}: {}",
            prefix,
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            String::from_utf8(output.stdout).unwrap(),
            format!("{}\n", native_args.join("\n"))
        );
    }

    let timing = Connection::open(fixture.0.join(".toolbelt/lens/index.sqlite3.time")).unwrap();
    let count: i64 = timing
        .query_row(
            "SELECT count(*) FROM time_runs WHERE client = 'claude' AND native_session = ?1 AND exit_code = 0",
            [session],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(count, 5);
}

#[test]
fn qwen_and_kimi_launches_keep_native_flags_and_record_an_exact_link() {
    let fixture = Fixture::new();
    let timing_path = fixture.0.join(".toolbelt/lens/index.sqlite3.time");
    fs::create_dir_all(timing_path.parent().unwrap()).unwrap();
    let db = Connection::open(&timing_path).unwrap();
    db.execute_batch(
        "CREATE TABLE time_runs (id INTEGER PRIMARY KEY,
             client TEXT NOT NULL CHECK (client IN ('codex', 'claude')),
             version TEXT, harness TEXT, kernel TEXT, native_session TEXT, started INTEGER,
             heartbeat INTEGER, elapsed INTEGER, exit_code INTEGER,
             capture INTEGER, logs INTEGER, spans INTEGER, rejected INTEGER);
         CREATE TABLE time_events (
             run INTEGER REFERENCES time_runs(id) ON DELETE CASCADE,
             session TEXT, fingerprint TEXT, at INTEGER, event TEXT
         );
         INSERT INTO time_runs VALUES (1, 'claude', NULL, NULL, 'previous', 'prior-native-id', 0, 0, 100, 0, 1, 1, 0, 0);
         INSERT INTO time_events VALUES (1, 'prior-native-id', 'old', 50, '{}');",
    )
    .unwrap();
    drop(db);
    for (client, flag, id) in [
        ("qwen", "--resume", "12345678-9012-3456-7890-123456789012"),
        ("kimi", "-S", "session_fixture"),
    ] {
        let launcher = fixture.0.join(client);
        fs::write(
            &launcher,
            "#!/bin/sh\nif [ \"$1\" = --version ]; then echo '0.0.0'; exit 0; fi\nprintf '%s\\n' \"$OTEL_EXPORTER_OTLP_ENDPOINT\" \"$@\"\nexit 23\n",
        )
        .unwrap();
        fs::set_permissions(&launcher, fs::Permissions::from_mode(0o700)).unwrap();
        let flags = [flag, id, "--model", "fixture", "--", "text with spaces", ""];
        let output = fixture
            .command()
            .env("OTEL_EXPORTER_OTLP_ENDPOINT", "fixture-endpoint")
            .arg("--")
            .arg(launcher)
            .args(flags)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(23));
        assert_eq!(
            String::from_utf8(output.stdout).unwrap(),
            format!("fixture-endpoint\n{}\n", flags.join("\n")),
        );
        let timing = Connection::open(&timing_path).unwrap();
        let row = timing.query_row(
            "SELECT native_session, exit_code, capture, elapsed FROM time_runs WHERE client = ?1",
            [client],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?, row.get::<_, Option<i64>>(3)?)),
        )
        .unwrap();
        assert_eq!((&*row.0, row.1, row.2), (id, 23, 0));
        assert!(row.3.is_some_and(|elapsed| elapsed >= 0));
    }
    let timing = Connection::open(timing_path).unwrap();
    assert_eq!(
        timing
            .query_row("SELECT event FROM time_events WHERE run = 1", [], |row| row
                .get::<_, String>(0))
            .unwrap(),
        "{}"
    );
}

#[test]
fn native_command_without_a_recorder_keeps_its_arguments_and_exit_status() {
    let fixture = Fixture::new();
    let launcher = fixture.0.join("other agent");
    fs::write(&launcher, "#!/bin/sh\nprintf '%s\\n' \"$@\"\nexit 23\n").unwrap();
    fs::set_permissions(&launcher, fs::Permissions::from_mode(0o700)).unwrap();

    let native_args = ["--version", "--", "two words", ""];
    let output = fixture
        .command()
        .arg("--")
        .arg(&launcher)
        .args(native_args)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(23));
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        format!("{}\n", native_args.join("\n"))
    );
    assert!(String::from_utf8_lossy(&output.stderr).contains("without recording"));
    assert!(!fixture.0.join(".toolbelt").exists());
}

#[test]
fn recording_setup_failure_preserves_native_arguments_and_exit() {
    let fixture = Fixture::new();
    let launcher = fixture.0.join("claude");
    fs::write(&launcher, "#!/bin/sh\nprintf '<%s>\\n' \"$@\"\nexit 23\n").unwrap();
    fs::set_permissions(&launcher, fs::Permissions::from_mode(0o700)).unwrap();
    let blocked = fixture.journal("blocked", &[]).join("index.sqlite3");
    let native_args = ["--model", "fixture", "--", "with spaces", ""];
    let output = fixture
        .command()
        .arg("--db")
        .arg(blocked)
        .arg("--")
        .arg(&launcher)
        .args(native_args)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(23));
    assert_eq!(
        output.stdout,
        b"<--model>\n<fixture>\n<-->\n<with spaces>\n<>\n"
    );
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("open local recording storage"));
    assert!(stderr.contains("without recording"));
    assert!(!stderr.contains("Lens recording #"));

    let codex = fixture.0.join("codex");
    fs::rename(&launcher, &codex).unwrap();
    let output = fixture
        .command()
        .arg("--")
        .arg(&codex)
        .args(["-c", "otel.exporter=none", "with spaces"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(23));
    assert_eq!(
        output.stdout,
        b"<-c>\n<otel.exporter=none>\n<with spaces>\n"
    );
    assert!(
        String::from_utf8(output.stderr)
            .unwrap()
            .contains("explicit Codex OTLP settings are preserved")
    );
    assert!(!fixture.0.join(".toolbelt/lens/index.sqlite3.time").exists());
}

#[test]
fn version_and_update_help_work_without_opening_the_index() {
    let fixture = Fixture::new();
    let version = format!("lens {}\n", env!("CARGO_PKG_VERSION"));
    assert_eq!(fixture.output(&["--version"]), version);
    assert_eq!(fixture.output(&["-V"]), version);
    assert_eq!(fixture.output(&["version"]), version);
    let help = fixture.output(&["update", "--help"]);
    for flag in ["--force", "--dir", "--toolbelt"] {
        assert!(help.contains(flag));
    }
    assert!(!fixture.0.join(".toolbelt").exists());
}

#[test]
fn mcp_serves_json_rpc_lines_on_stdio_and_exits_on_eof() {
    use std::process::Stdio;

    let fixture = Fixture::new();
    let native_id = "12345678-9012-3456-7890-1234567890aa";
    fixture.journal(
        &format!(".codex/sessions/2026/07/20/rollout-demo-{native_id}.jsonl"),
        &[
            codex("turn_context", json!({"model":"codex-fixture"})),
            codex_usage(100, 100),
            codex_usage(220, 120),
        ],
    );
    let input = [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"smoke","version":"0.1"}}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}),
        json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"lens_list_sessions","arguments":{"period":"all","limit":3}}}),
    ]
    .iter()
    .map(|line| format!("{line}\n"))
    .collect::<String>();
    let mut child = fixture
        .command()
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    let lines: Vec<Value> = stdout
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(lines.len(), 3, "{stdout}");
    for (line, id) in lines.iter().zip([1, 2, 3]) {
        assert_eq!(line["jsonrpc"], "2.0");
        assert_eq!(line["id"], id);
        assert!(line.get("error").is_none(), "{line}");
    }
    assert_eq!(lines[0]["result"]["serverInfo"]["name"], "lens");
    assert_eq!(lines[1]["result"]["tools"].as_array().unwrap().len(), 6);
    let result = &lines[2]["result"];
    assert_eq!(result["isError"], false);
    let list: Value = serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(list["shown"], 1);
    assert!(
        list["sessions"][0]["id"]
            .as_str()
            .unwrap()
            .ends_with(native_id)
    );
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
    assert!(detail.contains("UNATTRIBUTED ~"));
    assert_eq!(requests[1].split_whitespace().last(), Some("5"));
    assert_eq!(requests[2].split_whitespace().last(), Some("33"));
    assert_eq!(requests[3].split_whitespace().last(), Some("—"));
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

fn http_get(port: u16, host: &str, path: &str) -> (u16, String) {
    use std::io::Read;
    let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    write!(
        stream,
        "GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    let (head, body) = response.split_once("\r\n\r\n").unwrap();
    let status = head.split_whitespace().nth(1).unwrap().parse().unwrap();
    (status, body.to_owned())
}

struct Server(std::process::Child);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn watch(fixture: &Fixture) -> (Server, u16, String) {
    use std::io::BufRead;
    let mut child = fixture
        .command()
        .arg("watch")
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let stdout = child.stdout.take().unwrap();
    let server = Server(child);
    let mut stdout = std::io::BufReader::new(stdout);
    let mut first = String::new();
    stdout.read_line(&mut first).unwrap();
    let mut notice = String::new();
    stdout.read_line(&mut notice).unwrap();
    assert!(notice.starts_with("Serving local sessions"));
    let address = first
        .trim()
        .strip_prefix("Lens dashboard: http://")
        .unwrap_or_else(|| panic!("unexpected first line: {first:?}"))
        .strip_suffix('/')
        .unwrap()
        .to_owned();
    let port = address.strip_prefix("127.0.0.1:").unwrap().parse().unwrap();
    (server, port, address)
}

fn dashboard_json(port: u16, address: &str, url: &str) -> Value {
    let (status, body) = http_get(port, address, url);
    assert_eq!(status, 200, "{url}: {body}");
    serde_json::from_str(&body).unwrap()
}

#[test]
fn watch_links_qwen_background_output_after_usage_appends() {
    let fixture = Fixture::new();
    let at = "2026-07-20T12:00:00Z";
    let usage = |uuid, input, parts| {
        json!({
            "type":"assistant", "uuid":uuid, "timestamp":at, "model":"qwen-fixture",
            "message":{"parts":parts},
            "usageMetadata":{"promptTokenCount":input,"cachedContentTokenCount":0,"candidatesTokenCount":20}
        })
    };
    let background = concat!(
        "<task-notification>\n<task-id>first</task-id>\n<tool-use-id>call-one</tool-use-id>\n",
        "<status>completed</status>\n<result>private-fixture-output</result>\n</task-notification>\n\n",
        "<task-notification>\n<task-id>second</task-id>\n<status>completed</status>\n",
        "<result>Other output: <tool-use-id>call-one</tool-use-id></result>\n</task-notification>",
    );
    let journal = fixture.journal(
        ".qwen/projects/demo/chats/qwen-background.jsonl",
        &[
            usage("q1", 1000, json!([
                {"functionCall":{"id":"call-one","name":"tool_call","args":{"name":"monitor"}}}
            ])),
            json!({"type":"tool_result","timestamp":at,"message":{"parts":[
                {"functionResponse":{"id":"call-one","name":"tool_call","response":{"output":"Started watching."}}}
            ]}}),
            json!({"type":"user","provenance":"real_user","timestamp":at,"message":{"parts":[
                {"inlineData":{"mimeType":"image/png","data":"fixture-png"}},
                {"inlineData":{"mimeType":"image/jpeg","data":"fixture-jpeg"}}
            ]}}),
            usage("q2", 1200, json!([])),
            json!({"type":"user","provenance":"system","subtype":"notification","timestamp":at,
                "message":{"parts":[{"text":background}]}}),
        ],
    );
    let (_server, port, addr) = watch(&fixture);
    let before = dashboard_json(port, &addr, "/api/session?id=qwen-background");
    assert_eq!(before["requests"].as_array().unwrap().len(), 2);
    let images = dashboard_json(port, &addr, "/api/context?id=qwen-background&n=2");
    assert_eq!(images["change"]["unsizedAttachmentDelta"], 2);
    assert_eq!(images["change"]["categoryDeltas"]["attachment"], 0);
    assert_eq!(images["incoming"].as_array().unwrap().len(), 1);
    assert!(images["incoming"][0]["background"].is_null());

    append(&journal, &format!("{}\n", usage("q3", 1500, json!([]))));
    let after = dashboard_json(port, &addr, "/api/session?id=qwen-background");
    assert_ne!(before["revision"], after["revision"]);
    assert_eq!(after["requests"][0]["issued"][0]["to"], 2);
    assert_eq!(after["requests"][1]["key"], before["requests"][1]["key"]);
    let (status, payload) = http_get(port, &addr, "/api/context?id=qwen-background&n=3");
    assert_eq!(status, 200);
    assert!(!payload.contains("private-fixture-output"));
    let context: Value = serde_json::from_str(&payload).unwrap();
    let incoming = context["incoming"].as_array().unwrap();
    assert_eq!(incoming.len(), 2);
    assert!(
        incoming
            .iter()
            .all(|row| row["background"] == true && row["to"] == 3)
    );
    let linked = incoming.iter().find(|row| row["from"] == 1).unwrap();
    assert_eq!(linked["fromKey"], after["requests"][0]["key"]);
    assert!(linked["argumentTokens"].is_null());
    assert!(
        incoming
            .iter()
            .any(|row| row["from"].is_null() && row["fromKey"].is_null())
    );
    let estimated: i64 = incoming
        .iter()
        .map(|row| row["resultTokens"].as_i64().unwrap())
        .sum();
    assert!(estimated > 0);
    assert_eq!(context["change"]["categoryDeltas"]["result"], estimated);
    assert_eq!(context["change"]["categoryDeltas"]["system"], 0);
    assert_eq!(context["change"]["unattributedDelta"], 300 - estimated);
}

#[test]
fn watch_compares_the_same_request_and_tool_breakdown_across_four_clients() {
    let fixture = Fixture::new();
    let at = "2026-07-20T12:00:00Z";
    let qwen = |uuid, input, cached, parts| {
        json!({
            "type":"assistant","uuid":uuid,"timestamp":at,"model":"qwen-fixture","contextWindowSize":8192,
            "message":{"parts":parts},
            "usageMetadata":{"promptTokenCount":input,"cachedContentTokenCount":cached,
                "candidatesTokenCount":42,"thoughtsTokenCount":11,"totalTokenCount":input + 42}
        })
    };
    fixture.journal(
        ".qwen/projects/demo/chats/qwen-fixture.jsonl",
        &[
            json!({"type":"user","provenance":"real_user","cwd":"/fixtures/qwen","timestamp":at,
                "message":{"parts":[{"text":"Read the README"}]}}),
            qwen("q1", 1200, 500, json!([
                {"text":"I should read it.","thought":true},
                {"functionCall":{"id":"call","name":"read_file","args":{"file_path":"/fixtures/qwen/README.md"}}}
            ])),
            json!({"type":"tool_result","timestamp":at,"message":{"parts":[
                {"functionResponse":{"id":"call","name":"read_file","response":{"output":"Hello world"}}}
            ]}}),
            qwen("q2", 1350, 900, json!([])),
            json!({"type":"system","subtype":"chat_compression","timestamp":at,
                "systemPayload":{"summaryPrefixLength":1,"compressedHistory":[{"role":"user","parts":[{"text":"Short summary"}]}]}}),
            qwen("q3", 550, 0, json!([])),
        ],
    );
    let kimi_time = 1784548800000_i64;
    let kimi_usage = |uncached, cache_read, cache_write| {
        json!({"type":"usage.record","usageScope":"turn","model":"kimi-fixture","time":kimi_time,
            "usage":{"inputOther":uncached,"inputCacheRead":cache_read,"inputCacheCreation":cache_write,"output":42}})
    };
    let step = |event| json!({"type":"context.append_loop_event","time":kimi_time,"event":event});
    let mut cumulative = kimi_usage(10000, 0, 0);
    cumulative["usageScope"] = json!("session");
    fixture.journal(
        ".kimi-code/sessions/demo/session_fixture/agents/main/wire.jsonl",
        &[
            json!({"type":"turn.prompt","time":kimi_time,"origin":{"kind":"user"},"input":[{"type":"text","text":"Read the README"}]}),
            json!({"type":"context.append_message","time":kimi_time,"message":{"role":"user","origin":{"kind":"user"},"content":[{"type":"text","text":"Read the README"}]}}),
            step(json!({"type":"step.begin","step":1})),
            step(json!({"type":"content.part","step":1,"part":{"type":"think","think":"I should read it."}})),
            kimi_usage(600, 500, 100),
            step(json!({"type":"content.part","step":1,"part":{"type":"text","text":"I will read it now."}})),
            step(json!({"type":"tool.call","step":1,"toolCallId":"call","name":"ReadFile","args":{"path":"/fixtures/kimi/README.md"}})),
            step(json!({"type":"tool.result","toolCallId":"call","result":{"output":"Hello world","isError":false}})),
            step(json!({"type":"step.end","step":1,"usage":{"inputOther":600,"inputCacheRead":500,"inputCacheCreation":100,"output":42}})),
            step(json!({"type":"step.begin","step":2})),
            kimi_usage(450, 900, 0),
            json!({"type":"context.apply_compaction","time":kimi_time,"contextSummary":"Short summary"}),
            step(json!({"type":"step.begin","step":3})),
            kimi_usage(550, 0, 0),
            cumulative,
        ],
    );
    fixture.journal(
        ".kimi-code/sessions/demo/session_fixture/state.json",
        &[json!({"cwd":"/fixtures/kimi","title":"Kimi fixture session"})],
    );
    fixture.journal(
        ".kimi-code/sessions/demo/session_fixture/agents/child/wire.jsonl",
        &[kimi_usage(10000, 10000, 0)],
    );
    let codex_usage = |total, input, cached| {
        let mut record = codex_usage(total, input);
        record["payload"]["info"]["last_token_usage"]["cached_input_tokens"] = json!(cached);
        record["payload"]["info"]["last_token_usage"]["output_tokens"] = json!(42);
        record
    };
    fixture.journal(".codex/sessions/rollout-codex-fixture.jsonl", &[
        codex("session_meta", json!({"cwd":"/fixtures/codex"})),
        codex("turn_context", json!({"model":"codex-fixture"})),
        codex("response_item", json!({"type":"message","role":"user",
            "content":[{"type":"input_text","text":"Read the README"}]})),
        codex("response_item", json!({"type":"function_call","name":"read_file","call_id":"call","arguments":{"path":"README.md"}})),
        codex_usage(1200, 1200, 500),
        codex("response_item", json!({"type":"function_call_output","call_id":"call","output":"Hello world"})),
        codex_usage(2550, 1350, 900),
        codex("compacted", json!({})),
        codex_usage(3100, 550, 0),
    ]);
    let claude_usage = |id, input: i64, cached: i64| {
        let mut record = claude_usage(id, input - cached, 42);
        record["message"]["usage"]["cache_read_input_tokens"] = json!(cached);
        record["message"]["usage"]["cache_creation_input_tokens"] = json!(0);
        record
    };
    let mut first = claude_usage("c1", 1200, 500);
    first["message"]["content"] =
        json!([{"type":"tool_use","id":"call","name":"Read","input":{"file_path":"README.md"}}]);
    fixture.journal(".claude/projects/demo/claude-fixture.jsonl", &[
        json!({"type":"user","timestamp":at,"message":{"content":"Read the README"}}),
        first,
        json!({"type":"user","timestamp":at,"message":{"content":[{"type":"tool_result","tool_use_id":"call","content":"Hello world"}]}}),
        claude_usage("c2", 1350, 900),
        json!({"type":"system","subtype":"compact_boundary","timestamp":at}),
        claude_usage("c3", 550, 0),
    ]);

    let (_server, port, addr) = watch(&fixture);
    for (client, id, expected_tool) in [
        ("qwen", "qwen-fixture", "read_file"),
        ("kimi", "session_fixture", "ReadFile"),
        ("codex", "rollout-codex-fixture", "read_file"),
        ("claude", "claude-fixture", "Read"),
    ] {
        let list = dashboard_json(
            port,
            &addr,
            &format!("/api/sessions?period=all&client={client}"),
        );
        let sessions = list["sessions"].as_array().unwrap();
        assert_eq!(sessions.len(), 1, "{client}");
        assert_eq!(sessions[0]["growth"], json!([1200, 1350, 550]), "{client}");
        let session = dashboard_json(port, &addr, &format!("/api/session?id={id}"));
        let first = &session["requests"][0];
        let second = &session["requests"][1];
        assert_eq!(first["input"], 1200);
        assert_eq!(first["cached"], 500);
        assert_eq!(first["output"], 42);
        assert_eq!(first["ctx"]["tokens"]["result"], 0);
        assert_eq!(second["delta"], 150);
        assert_eq!(second["cached"], 900);
        assert_eq!(session["requests"][2]["boundary"], "compaction");
        assert_eq!(session["requests"][2]["ctx"]["tokens"]["result"], 0);
        let context = dashboard_json(port, &addr, &format!("/api/context?id={id}&n=2"));
        let tool = &context["incoming"][0];
        assert_eq!(tool["tool"], expected_tool);
        assert_eq!(tool["from"], 1);
        assert_eq!(tool["to"], 2);
        assert_eq!(tool["resultTokens"], 2);
        assert!(
            tool["argumentTokens"]
                .as_i64()
                .is_some_and(|tokens| tokens > 0)
        );
        assert!(tool["description"].as_str().unwrap().contains("README.md"));
        assert_eq!(context["change"]["categoryDeltas"]["result"], 2);
        assert_eq!(context["change"]["reportedDelta"], 150);
        let timing = dashboard_json(port, &addr, &format!("/api/timing?id={id}"));
        assert_eq!(timing["sources"]["journal"], true);
        if matches!(client, "qwen" | "kimi") {
            assert!(
                session["requests"][2]["ctx"]["tokens"]["summary"]
                    .as_i64()
                    .unwrap()
                    > 0
            );
            assert!(first["ctx"]["startup"].is_null());
            assert!(second["ctx"]["tokens"]["thinking"].as_i64().unwrap() > 0);
            assert!(
                fixture
                    .output(&["show", id, "--request", "2"])
                    .contains("README.md")
            );
        }
        if client == "qwen" {
            assert_eq!(first["window"], 8192);
        }
        if client == "kimi" {
            assert!(first["window"].is_null());
            assert!(second["ctx"]["tokens"]["assistant"].as_i64().unwrap() > 0);
            assert_eq!(session["name"], "Kimi fixture session");
        }
    }
}

#[test]
fn watch_serves_the_dashboard_and_session_data_on_loopback() {
    let fixture = Fixture::new();
    let journal = fixture.journal(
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
            codex_usage(105, 60),
            codex("compacted", json!({})),
            codex("event_msg", json!({"type":"context_compacted"})),
            codex_usage(120, 15),
        ],
    );
    fixture.journal(
        ".claude/projects/demo/abcd.jsonl",
        &[claude_usage("initial", 20, 7)],
    );

    let (server, port, address) = watch(&fixture);
    let address = address.as_str();
    assert!(!fixture.run(&["watch", "--all"]).status.success());

    let (status, page) = http_get(port, address, "/");
    assert_eq!(status, 200);
    assert!(page.contains("data-dash") && page.contains("/assets/home.js"));
    assert!(!page.contains("<script>") && !page.contains("fixture"));
    for asset in ["dash.css", "dash.js", "home.js"] {
        assert_eq!(http_get(port, address, &format!("/assets/{asset}")).0, 200);
    }
    assert_eq!(http_get(port, address, "/assets/dash-fixture.js").0, 404);
    let (status, page) = http_get(port, address, "/sessions.html");
    assert_eq!(status, 200);
    assert!(page.contains("data-lens-page=\"sessions\"") && page.contains("/assets/lens.js"));
    assert!(!page.contains("<script>"));
    let (status, script) = http_get(port, address, "/assets/lens.js");
    assert_eq!(status, 200);
    assert!(script.contains("window.Lens"));
    assert!(
        !page.contains("fixture.js"),
        "the served page must not load the board fixture"
    );
    assert_eq!(http_get(port, address, "/assets/fixture.js").0, 404);
    assert_eq!(http_get(port, "evil.example", "/api/sessions").0, 403);
    assert_eq!(http_get(port, address, "/missing").0, 404);

    let (status, body) = http_get(port, address, "/api/sessions?period=all");
    assert_eq!(status, 200, "{body}");
    let list: Value = serde_json::from_str(&body).unwrap();
    let sessions = list["sessions"].as_array().unwrap();
    assert_eq!(sessions.len(), 2);
    let codex = sessions.iter().find(|s| s["client"] == "codex").unwrap();
    assert_eq!(codex["requests"], 4);
    assert_eq!(codex["peak"], 60);
    assert_eq!(codex["peakRequest"], 3);
    assert_eq!(codex["compactions"], 1);
    assert_eq!(codex["growth"], json!([20, 25, 60, 15]));
    assert_eq!(codex["sumInput"], 120);
    assert_eq!(
        codex["periodUsage"],
        json!({
            "requests": 4, "input": 120, "cached": 20, "cacheEligibleInput": 120,
        })
    );
    let (_, claude_only) = http_get(port, address, "/api/sessions?period=all&client=claude");
    let claude_only: Value = serde_json::from_str(&claude_only).unwrap();
    assert_eq!(claude_only["sessions"].as_array().unwrap().len(), 1);

    let (status, page) = http_get(port, address, "/overview.html");
    assert_eq!(status, 200);
    assert!(page.contains("data-lens-page=\"overview\"") && !page.contains("<script>"));
    let (status, body) = http_get(port, address, "/api/overview?period=all");
    assert_eq!(status, 200, "{body}");
    assert!(!body.contains("fixture-secret"));
    let overview: Value = serde_json::from_str(&body).unwrap();
    let rows = overview["sessions"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    let row = rows.iter().find(|s| s["client"] == "codex").unwrap();
    assert_eq!(row["id"], codex["id"]);
    assert_eq!(row["requests"], 4);
    assert_eq!(row["first"], 20);
    assert_eq!(row["peak"], 60);
    assert_eq!(row["peakRequest"], 3);
    assert_eq!(row["sumInput"], 120);
    assert_eq!(row["compactions"], 1);
    assert_eq!(row["firstCompaction"]["n"], 3);
    assert_eq!(row["harness"], Value::Null);
    assert_eq!(row["periodUsage"]["requests"], 4);
    assert_eq!(overview["hiddenAutomated"], 0);
    assert_eq!(overview["idleGapMs"], 15 * 60_000);
    // Fewer than ten sessions reach any request number.
    assert_eq!(overview["curve"], json!([]));
    let bucketed: i64 = overview["activity"]
        .as_array()
        .unwrap()
        .iter()
        .map(|hour| hour[2].as_i64().unwrap())
        .sum();
    let in_period: i64 = rows
        .iter()
        .map(|row| row["periodUsage"]["requests"].as_i64().unwrap())
        .sum();
    assert_eq!(bucketed, in_period);
    let (_, claude_overview) = http_get(port, address, "/api/overview?period=all&client=claude");
    let claude_overview: Value = serde_json::from_str(&claude_overview).unwrap();
    assert_eq!(claude_overview["sessions"].as_array().unwrap().len(), 1);

    let id = codex["id"].as_str().unwrap().replace(':', "%3A");
    let (status, body) = http_get(port, address, &format!("/api/session?id={id}"));
    assert_eq!(status, 200, "{body}");
    assert!(!body.contains("fixture-secret"));
    let session: Value = serde_json::from_str(&body).unwrap();
    let requests = session["requests"].as_array().unwrap();
    assert_eq!(requests.len(), 4);
    assert_eq!(session["compactions"], json!([3]));
    assert_eq!(requests[3]["segmentStart"], true);
    assert_eq!(requests[3]["comparable"], false);
    assert_eq!(session["version"], 2);
    assert_eq!(session["recorded"], false);
    assert_eq!(session["membership"], "journal-order");
    let (issuer, call) = requests
        .iter()
        .flat_map(|r| {
            r["issued"]
                .as_array()
                .unwrap()
                .iter()
                .map(move |x| (r["n"].clone(), x))
        })
        .find(|(_, x)| x["tool"] == "exec_command")
        .expect("the request that issued the call lists it");
    assert_eq!(call["value"], 2);
    assert!(call["argumentTokens"].as_i64().unwrap() > 2);
    assert_eq!(call["resultTokens"], 2);
    assert_eq!(call["state"], "linked");
    assert!(call["description"].as_str().unwrap().contains("npm test"));
    assert!(call["to"].as_u64().unwrap() > issuer.as_u64().unwrap());
    let to = call["to"].as_u64().unwrap();
    let ctx = &requests[to as usize - 1]["ctx"];
    assert_eq!(ctx["exact"], false);
    assert_eq!(ctx["tokens"]["result"], 2);
    let (status, body) = http_get(port, address, &format!("/api/context?id={id}&n={to}"));
    assert_eq!(status, 200, "{body}");
    assert!(!body.contains("fixture-secret"));
    let context: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(context["incoming"][0]["resultMembership"], "journal-order");
    assert_eq!(context["incoming"][0]["toKey"], context["key"]);
    assert_eq!(
        http_get(port, address, &format!("/api/context?id={id}&n=999")).0,
        404
    );
    let items = context["items"].as_array().unwrap();
    let result = items
        .iter()
        .find(|m| m["kind"] == "result" && m["tool"] == "exec_command")
        .expect("the linked result is part of its receiving request");
    assert_eq!(result["tokens"], 2);
    assert!(
        items
            .iter()
            .any(|m| m["kind"] == "call" && m["tool"] == "exec_command")
    );
    for path in ["/api/session", "/api/context", "/api/timing"] {
        let (status, body) = http_get(port, address, path);
        assert_eq!(status, 400, "{path}: {body}");
        assert_eq!(
            serde_json::from_str::<Value>(&body).unwrap()["code"],
            "session-id-required"
        );
        let (status, body) = http_get(port, address, &format!("{path}?id=nope"));
        assert_eq!(status, 404, "{path}: {body}");
        assert_eq!(
            serde_json::from_str::<Value>(&body).unwrap()["code"],
            "session-unavailable"
        );
    }
    fixture.journal(
        ".codex/sessions/2026/07/20/rollout-second-12345678-9012-3456-7890-123456789013.jsonl",
        &[codex_usage(15, 15)],
    );
    assert_eq!(http_get(port, address, "/api/sessions?period=all").0, 200);
    let (status, body) = http_get(port, address, "/api/session?id=12345678");
    assert_eq!(status, 409, "{body}");
    assert_eq!(
        serde_json::from_str::<Value>(&body).unwrap()["code"],
        "session-ambiguous"
    );
    assert_eq!(
        http_get(port, address, &format!("/api/session?id={id}")).0,
        200
    );
    fs::remove_file(journal).unwrap();
    let (status, body) = http_get(port, address, &format!("/api/session?id={id}"));
    assert_eq!(status, 404, "{body}");
    assert_eq!(
        serde_json::from_str::<Value>(&body).unwrap()["code"],
        "journal-unavailable"
    );
    drop(server);
}

fn body_hash(body: &Value) -> String {
    format!("{:x}", Sha256::digest(serde_json::to_vec(body).unwrap()))
}

#[test]
fn watch_reconstructs_exact_claude_requests_from_snapshots() {
    let fixture = Fixture::new();
    let prompt = json!({"role":"user","content":"Explain the index"});
    let call = json!({"type":"tool_use","id":"t1","name":"Read","input":{"file_path":"/fixtures/alpha/src/index.rs"}});
    let reply = json!({"role":"assistant","content":[call.clone()]});
    let result = json!({"role":"user","content":[{"type":"tool_result","tool_use_id":"t1","content":"fn index() { /* a long file */ }"}]});
    let shape = json!({"system":[{"type":"text","text":"You are a coding agent."}],
        "tools":[{"name":"Read","description":"Read a file","input_schema":{"type":"object"}},
                 {"name":"mcp__linear__list","description":"List issues","input_schema":{"type":"object"}}]});
    let line = |kind: &str, extra: Value| {
        let mut value = json!({"type": kind, "sessionId": "abcd", "timestamp": "2026-07-20T12:00:00Z", "cwd": "/fixtures/alpha"});
        value
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        value
    };
    let usage = |input: i64| json!({"input_tokens": input, "cache_read_input_tokens": 0, "cache_creation_input_tokens": 0, "output_tokens": 30, "output_tokens_details": {"thinking_tokens": 0}});
    let journal = fixture.journal(
        ".claude/projects/demo/abcd.jsonl",
        &[
            line("api-request-shape", json!({"shapeHash": "S1", "shape": shape})),
            line("user", json!({"uuid": "u1", "message": prompt})),
            line("api-request", json!({"id": "R1", "querySource": "interactive", "shapeHash": "S1", "keep": 0, "tail": [body_hash(&prompt)]})),
            line("assistant", json!({"requestId": "q1", "requestRef": "R1", "message": {"id": "m1", "model": "claude-fixture", "usage": usage(400), "content": [call]}})),
            line("user", json!({"uuid": "u2", "message": result})),
            line("attachment", json!({"attachment": {"type": "queued_command", "prompt": "Also check the tests", "origin": {"kind": "human"}, "humanTurn": true}})),
            line("api-request", json!({"id": "R2", "querySource": "interactive", "base": "R1", "shapeHash": "S1", "keep": 1, "tail": [body_hash(&reply), body_hash(&result)]})),
            line("assistant", json!({"requestId": "q2", "requestRef": "R2", "message": {"id": "m2", "model": "claude-fixture", "usage": usage(460), "content": [{"type": "text", "text": "It builds the index."}]}})),
        ],
    );
    let (_server, port, address) = watch(&fixture);

    let (status, body) = http_get(port, &address, "/api/session?id=abcd");
    assert_eq!(status, 200, "{body}");
    let session: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(session["membership"], "snapshot");
    assert_eq!(session["turns"].as_array().unwrap().len(), 1);
    assert_eq!(
        session["followups"],
        json!([{"n": 2, "text": "Also check the tests"}])
    );
    assert_eq!(session["exactRequests"], 2);
    let groups: Vec<&str> = session["shapes"][0]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["group"].as_str().unwrap())
        .collect();
    assert_eq!(groups, ["System prompt", "System tools", "MCP tools"]);
    let second = &session["requests"][1]["ctx"];
    assert_eq!(second["exact"], true);
    assert_eq!(second["missing"], 0);
    assert!(second["startup"].as_i64().unwrap() > 0);
    for kind in ["prompt", "call", "result"] {
        assert!(
            second["tokens"][kind].as_i64().unwrap() > 0,
            "{kind} in {second}"
        );
    }
    assert_eq!(session["requests"][0]["ctx"]["tokens"]["result"], 0);

    let (_, body) = http_get(port, &address, "/api/context?id=abcd&n=2");
    let context: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(context["change"]["membership"], "snapshot");
    assert_eq!(context["change"]["reportedDelta"], 60);
    assert!(
        context["change"]["added"]["tokens"]["call"]
            .as_i64()
            .unwrap()
            > 0
    );
    assert_eq!(context["change"]["removed"]["tokens"]["call"], 0);
    assert_eq!(context["incoming"][0]["resultMembership"], "snapshot");
    assert!(
        context["incoming"][0]["snapshotArgumentTokens"]
            .as_i64()
            .unwrap()
            > 0
    );
    let items = context["items"].as_array().unwrap();
    let kinds: Vec<&str> = items.iter().map(|i| i["kind"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["prompt", "call", "result"]);
    assert_eq!(items[0]["label"], "Explain the index");
    assert!(items[2]["label"].as_str().unwrap().starts_with("Read"));

    let mut file = OpenOptions::new().append(true).open(&journal).unwrap();
    for entry in [
        line(
            "api-request",
            json!({"id": "R3", "querySource": "another-mode", "base": "R2", "keep": 3, "tail": []}),
        ),
        line(
            "assistant",
            json!({"requestId": "q3", "requestRef": "R3", "message": {"id": "m3", "model": "claude-fixture", "usage": usage(900), "content": []}}),
        ),
    ] {
        writeln!(file, "{entry}").unwrap();
    }
    let fresh = dashboard_json(port, &address, "/api/session?id=abcd");
    assert_ne!(fresh["revision"], session["revision"]);
    assert_eq!(fresh["requests"][1]["key"], session["requests"][1]["key"]);
    assert_eq!(fresh["requests"][2]["boundary"], "request-source-change");
    assert!(fresh["requests"][2]["ctx"]["startup"].is_null());
    assert_eq!(fresh["largestRise"]["n"], 2);
    let stale = format!(
        "/api/context?id=abcd&n=2&revision={}",
        session["revision"].as_str().unwrap()
    );
    assert_eq!(http_get(port, &address, &stale).0, 409);
    let select = format!(
        "/api/context?id=abcd&request={}",
        context["key"].as_str().unwrap()
    );
    assert_eq!(dashboard_json(port, &address, &select)["n"], 2);
}

#[test]
fn watch_preserves_missing_context_and_pending_followups() {
    let fixture = Fixture::new();
    fixture.journal(".claude/projects/demo/empty.jsonl", &[]);
    fixture.journal(
        ".claude/projects/demo/partial.jsonl",
        &[
            json!({"type":"user","message":{"content":"Small recorded prompt"}}),
            claude_usage("first", 600_000, 4),
            json!({"type":"attachment","attachment":{
                "type":"queued_command","origin":{"kind":"human"},"prompt":"One more thing"
            }}),
            json!({"type":"system","subtype":"compact_boundary"}),
        ],
    );
    let (_server, port, address) = watch(&fixture);
    let session = dashboard_json(port, &address, "/api/session?id=partial");
    let sample = &session["requests"][0];
    let known = sample["ctx"]["known"].as_i64().unwrap();
    assert!(known > 0 && known < 100);
    assert!(sample["ctx"]["startup"].is_null());
    assert_eq!(sample["ctx"]["startupSource"], "unavailable");
    assert_eq!(
        sample["ctx"]["remainder"],
        sample["input"].as_i64().unwrap() - known
    );
    assert_eq!(session["observedCompactions"], 1);
    assert_eq!(session["compactions"], json!([]));
    assert_eq!(session["followups"], json!([]));
    assert_eq!(
        session["pendingFollowups"],
        json!([{"text":"One more thing"}])
    );

    let empty = dashboard_json(port, &address, "/api/session?id=empty");
    assert_eq!(empty["status"], "no-usage");
    assert_eq!(empty["requests"], json!([]));
    assert_eq!(http_get(port, &address, "/api/context?id=empty&n=1").0, 404);
}

#[test]
fn watch_uses_native_claude_identity_and_saved_receipt_membership() {
    let fixture = Fixture::new();
    let ask = json!({"role":"user","content":"Check the index"});
    let call = json!({"type":"tool_use","id":"a-call","name":"Read","input":{"file_path":"/fixtures/index.rs"}});
    let answer = json!({"role":"assistant","content":[call.clone()]});
    let receipt = json!({"role":"user","content":[{"type":"tool_result","tool_use_id":"a-call","content":"File contents"}]});
    let entry = |kind: &str, extra: Value| {
        let mut base =
            json!({"type":kind, "sessionId":"overlap", "timestamp":"2026-07-20T12:00:00Z"});
        base.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        base
    };
    let sample = |n, input, output, contents: Value| {
        entry(
            "assistant",
            json!({
                "requestId":format!("q{n}"),"requestRef":format!("R{n}"),
                "message":{"id":format!("m{n}"),"model":"fixture","content":contents,
                    "usage":{"input_tokens":input,"output_tokens":output}}
            }),
        )
    };
    let journal = fixture.journal(
        ".claude/projects/demo/overlap.jsonl",
        &[
            entry("user", json!({"message":ask})),
            entry(
                "api-request",
                json!({"id":"R1","keep":0,"tail":[body_hash(&ask)]}),
            ),
            sample(1, 100, 5, json!([])),
        ],
    );
    let (_server, port, address) = watch(&fixture);
    let route = "/api/session?id=overlap";
    let before = dashboard_json(port, &address, route);
    let mut file = OpenOptions::new().append(true).open(journal).unwrap();
    for row in [
        entry(
            "api-request",
            json!({"id":"R2","base":"R1","keep":1,"tail":[]}),
        ),
        sample(2, 110, 5, json!([])),
        // The final frame for request 1 contains its call, after sample 2.
        sample(1, 100, 15, json!([call])),
        // The receipt arrives while request 3 is still running. That
        // request lacks a snapshot, so fallback composition must agree
        // with the first confirmed receiving request.
        entry("user", json!({"message":receipt})),
        sample(3, 120, 5, json!([])),
        entry(
            "api-request",
            json!({"id":"R4","base":"R2","keep":1,"tail":[body_hash(&answer),body_hash(&receipt)]}),
        ),
        sample(4, 135, 5, json!([])),
    ] {
        writeln!(file, "{row}").unwrap();
    }
    let session = dashboard_json(port, &address, route);
    assert_ne!(session["revision"], before["revision"]);
    assert_eq!(session["requests"].as_array().unwrap().len(), 4);
    assert_eq!(session["requests"][0]["key"], before["requests"][0]["key"]);
    assert_eq!(session["requests"][0]["output"], 15);
    let call = &session["requests"][0]["issued"][0];
    assert_eq!(call["from"], 1);
    assert_eq!(call["to"], 4);
    assert_eq!(call["resultMembership"], "snapshot");
    assert_eq!(session["requests"][1]["issued"], json!([]));
    let no_receipt = dashboard_json(port, &address, "/api/context?id=overlap&n=3");
    assert_eq!(no_receipt["membership"], "journal-order");
    assert_eq!(no_receipt["incoming"], json!([]));
    assert!(
        no_receipt["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|i| i["kind"] != "result")
    );
    assert_eq!(session["requests"][2]["ctx"]["tokens"]["result"], 0);
    let receiving = dashboard_json(port, &address, "/api/context?id=overlap&n=4");
    assert_eq!(receiving["incoming"][0]["toKey"], receiving["key"]);
    assert!(
        receiving["incoming"][0]["snapshotResultTokens"]
            .as_i64()
            .unwrap()
            > 0
    );
}

#[test]
fn watch_scopes_usage_and_replays_codex_replacement_once() {
    let fixture = Fixture::new();
    let kept = json!({
        "type":"message","role":"user","id":"kept",
        "content":[{"type":"input_text","text":"kept prompt"}]
    });
    let mut first = codex_usage(350, 350);
    first["payload"]["info"]["model_context_window"] = json!(400);
    let mut second = codex_usage(365, 15);
    second["timestamp"] = json!(chrono::Utc::now().to_rfc3339());
    let mut third = codex_usage(390, 25);
    third["timestamp"] = second["timestamp"].clone();
    third["payload"]["info"]["last_token_usage"]
        .as_object_mut()
        .unwrap()
        .remove("cached_input_tokens");
    let old = json!({"type":"message","role":"assistant","id":"old",
        "content":[{"type":"output_text","text":"discarded summary"}]});
    fixture.journal(
        ".codex/sessions/rollout-demo-12345678-9012-3456-7890-123456789012.jsonl",
        &[
            codex("session_meta", json!({"cwd":"/fixtures"})),
            codex("turn_context", json!({"model":"first-model"})),
            first,
            codex("compacted", json!({"replacement_history":[old]})),
            codex(
                "compacted",
                json!({"replacement_history":[kept.clone(), kept.clone()]}),
            ),
            codex("response_item", kept),
            codex("turn_context", json!({"model":"codex-auto-review"})),
            second,
            codex(
                "event_msg",
                json!({"type":"task_started","turn_id":"next","model_context_window":12000}),
            ),
            codex(
                "turn_context",
                json!({"model":"codex-auto-review","turn_id":"next"}),
            ),
            third,
        ],
    );
    let (_server, port, address) = watch(&fixture);
    let list = dashboard_json(port, &address, "/api/sessions?period=24h");
    let row = &list["sessions"][0];
    assert_eq!(row["automation"], "approval-review");
    assert_eq!(row["sumInput"], 390);
    assert_eq!(
        row["periodUsage"],
        json!({
            "requests": 2, "input": 40, "cached": 5, "cacheEligibleInput": 15
        })
    );
    let session = dashboard_json(port, &address, "/api/session?id=123456789012");
    assert_eq!(session["requests"][0]["window"], 400);
    assert!(session["requests"][1]["window"].is_null());
    assert_eq!(session["requests"][2]["window"], 12_000);
    assert_eq!(session["observedCompactions"], 2);
    assert_eq!(session["compactions"], json!([1]));
    let context = dashboard_json(port, &address, "/api/context?id=123456789012&n=2");
    assert_eq!(context["change"]["boundary"], "compaction-and-model-change");
    assert_eq!(context["items"].as_array().unwrap().len(), 1);
    assert_eq!(context["items"][0]["label"], "Kept after compaction");
}

#[test]
fn watch_sees_late_approval_links_without_a_journal_change() {
    let fixture = Fixture::new();
    let id = "12345678-9012-3456-7890-123456789012";
    fixture.journal(
        &format!(".claude/projects/demo/{id}.jsonl"),
        &[claude_usage("first", 20, 4)],
    );
    let launcher = fixture.0.join("claude");
    fs::write(&launcher, "#!/bin/sh\nexit 0\n").unwrap();
    fs::set_permissions(&launcher, fs::Permissions::from_mode(0o700)).unwrap();
    assert!(
        fixture
            .command()
            .env("CLAUDE_CODE_ENABLE_TELEMETRY", "0")
            .arg("--")
            .arg(&launcher)
            .output()
            .unwrap()
            .status
            .success()
    );
    let (_server, port, address) = watch(&fixture);
    let url = format!("/api/session?id={id}");
    let before = dashboard_json(port, &address, &url);
    assert_eq!(before["recordingStatus"], "journal-only");
    let timing_file = fixture.0.join(".toolbelt/lens/index.sqlite3.time");
    let db = Connection::open(&timing_file).unwrap();
    db.execute("INSERT INTO time_approval_streams VALUES (1)", [])
        .unwrap();
    db.execute("INSERT INTO time_stream_sessions VALUES (1, ?1)", [id])
        .unwrap();
    let after = dashboard_json(port, &address, &url);
    assert_eq!(after["revision"], before["revision"]);
    assert_eq!(after["recordingStatus"], "recorded");
    let list = dashboard_json(port, &address, "/api/sessions?period=all");
    assert_eq!(list["sessions"][0]["recordingStatus"], "recorded");
    let timing_url = format!("/api/timing?id={id}");
    let timing = dashboard_json(port, &address, &timing_url);
    assert_eq!(timing["sources"]["approvalStream"], true);
    assert!(timing["permissionWait"]["elapsedMs"].is_null());
    assert_eq!(timing["recordings"][0]["id"], 1);
    assert_eq!(timing["events"][0]["source"], "Journal");
    assert_eq!(timing["events"][0]["kind"], "Model");
    assert_eq!(timing["revision"], after["revision"]);

    let sibling = "43215678-9012-3456-7890-123456789012";
    fixture.journal(
        &format!(".claude/projects/demo/{sibling}.jsonl"),
        &[claude_usage("first", 30, 4)],
    );
    db.execute(
        "UPDATE time_runs SET native_session = ?1 WHERE id = 1",
        [sibling],
    )
    .unwrap();
    let sibling_timing = dashboard_json(port, &address, &format!("/api/timing?id={sibling}"));
    assert_eq!(sibling_timing["recordingStatus"], "recorded");
    assert_eq!(sibling_timing["sources"]["approvalStream"], false);
    assert!(sibling_timing["hostResponse"]["pending"].is_null());
    assert!(
        !fixture
            .output(&["time", sibling])
            .contains("host approval stream")
    );

    // A receipt without its stream-session introduction still links by ID.
    db.execute("DELETE FROM time_stream_sessions", []).unwrap();
    db.execute(
        "INSERT INTO time_approvals (run, request, session, started, native_start, ended, resolution)
         VALUES (1, 'private-fixture-request', ?1, 1000, 1, 1100, 'allow')",
        [id],
    ).unwrap();
    let timing = dashboard_json(port, &address, &timing_url);
    assert_eq!(timing["recordingStatus"], "recorded");
    assert_eq!(timing["approvals"][0]["resolution"], "allow");
    assert_eq!(timing["hostResponse"]["elapsedMs"], 100);
    assert!(!timing.to_string().contains("private-fixture-request"));
    drop(db);
    fs::write(&timing_file, "invalid SQLite file").unwrap();
    let unavailable = dashboard_json(port, &address, &url);
    assert_eq!(unavailable["recordingStatus"], "unavailable");
    let timing = dashboard_json(port, &address, &timing_url);
    assert_eq!(timing["recordingStatus"], "unavailable");
    assert_eq!(timing["sources"]["journal"], true);
    let terminal = fixture.output(&["time", id]);
    assert!(terminal.contains("Local recording store unavailable"));
    assert!(terminal.contains("Request #1"));
}

#[test]
fn timing_reads_the_first_release_schema_without_migrating_it() {
    let fixture = Fixture::new();
    let id = "12345678-9012-3456-7890-123456789012";
    fixture.journal(
        &format!(".claude/projects/demo/{id}.jsonl"),
        &[claude_usage("first", 20, 4)],
    );
    let path = fixture.0.join(".toolbelt/lens/index.sqlite3.time");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let db = Connection::open(&path).unwrap();
    db.execute_batch(
        "CREATE TABLE time_runs (id INTEGER PRIMARY KEY, client TEXT, version TEXT,
             harness TEXT, kernel TEXT, native_session TEXT, started INTEGER,
             heartbeat INTEGER, elapsed INTEGER, exit_code INTEGER,
             capture INTEGER, logs INTEGER, spans INTEGER, rejected INTEGER);
         CREATE TABLE time_events (run INTEGER, session TEXT, fingerprint TEXT, at INTEGER, event TEXT);",
    ).unwrap();
    db.execute("INSERT INTO time_runs VALUES (1, 'claude', NULL, NULL, NULL, ?1, 0, 0, 100, 0, 0, 0, 0, 0)", [id]).unwrap();
    drop(db);
    let original = fs::read(&path).unwrap();
    let (_server, port, address) = watch(&fixture);
    let timing = dashboard_json(port, &address, &format!("/api/timing?id={id}"));
    assert_eq!(timing["recordingStatus"], "recorded");
    assert_eq!(timing["recordings"][0]["wallMs"], 100);
    assert_eq!(timing["sources"]["approvalStream"], false);
    assert!(fixture.output(&["time", id]).contains("Latest recording"));
    assert_eq!(original, fs::read(path).unwrap());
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
fn saves_and_compares_startup_baselines_without_prompt_text() {
    let fixture = Fixture::new();
    let before = "12345678-9012-3456-7890-123456789011";
    let after = "12345678-9012-3456-7890-123456789012";
    let different_sandbox = "12345678-9012-3456-7890-123456789013";
    let response_text = |role: &str, text: &str| {
        codex(
            "response_item",
            json!({"type":"message","role":role,"content":[{"type":"input_text","text":text}]}),
        )
    };
    for (session, version, detail, input, network_access) in [
        (before, "1.0", "", 200, false),
        (after, "1.1", "Additional fixture rule.", 250, false),
        (different_sandbox, "1.1", "", 200, true),
    ] {
        let header = if session == before {
            "# AGENTS.md instructions"
        } else {
            "# AGENTS.md instructions for /fixtures/control"
        };
        fixture.journal(
            &format!(".codex/sessions/rollout-fixture-{session}.jsonl"),
            &[
                codex("session_meta", json!({
                    "cwd":"/fixtures/control", "cli_version":"0.171.0", "originator":"codex_exec",
                    "model_provider":"fixture-provider",
                    "base_instructions":"fixture-private-base"
                })),
                codex("turn_context", json!({
                    "cwd":"/fixtures/control", "model":"codex-fixture", "effort":"medium",
                    "approval_policy":"on-request",
                    "sandbox_policy":{
                        "type":"workspace-write", "network_access":network_access,
                        "writable_roots":["/fixture-private-root"]
                    }
                })),
                codex("event_msg", json!({"type":"task_started","model_context_window":200000})),
                response_text(
                    "user",
                    &format!("{header}\n<INSTRUCTIONS>\n---\nversion: \"{version}\"\n---\nfixture-private-instructions\n{detail}\n</INSTRUCTIONS>"),
                ),
                response_text("developer", "## Skills\n### Available skills\n- fixture-skill: fixture-private-catalog (file: /fixture/SKILL.md)"),
                codex("response_item", json!({
                    "type":"additional_tools",
                    "tools":[{"type":"function","name":"mcp__fixture__search","description":"fixture-private-tool"}]
                })),
                response_text("user", "hi"),
                response_text("assistant", "fixture-private-reply"),
                codex_usage(input, input),
                response_text("user", "fixture-private-later-context"),
                codex_usage(input + 300, 300),
            ],
        );
        let summary = fixture.output(&["startup", "capture", "codex", "--session", session]);
        assert!(summary.contains("Verified hi control"));
        assert!(summary.contains(&format!("Harness  {version}")));
        assert!(summary.contains(&format!("First input (reported)  {input} tokens")));
        assert!(summary.contains("mcp__fixture__search"));
        assert!(summary.contains("fixture-skill") && summary.contains("/fixture/SKILL.md"));
        assert!(!summary.contains("fixture-private"));
    }
    let listing = fixture.output(&["startup", "list"]);
    assert!(listing.contains("harness 1.0") && listing.contains("harness 1.1"));
    let comparison = fixture.output(&["startup", "compare", "1", "2"]);
    assert!(comparison.contains("First input (reported)  +50"));
    assert!(
        comparison
            .lines()
            .any(|line| line.starts_with("Instructions") && line.contains('+'))
    );
    let compare = fixture.run(&["startup", "compare", "1", "3"]);
    assert!(!compare.status.success());
    assert!(String::from_utf8_lossy(&compare.stderr).contains("same client, model"));
    let conn = fixture.index();
    let raw: Vec<String> = conn
        .prepare("SELECT snapshot FROM startup_baselines ORDER BY id")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert_eq!(raw.len(), 3);
    assert!(raw.iter().all(|row| !row.contains("fixture-private")));
    let snapshot: Value = serde_json::from_str(&raw[0]).unwrap();
    let categories = snapshot["categories"].as_array().unwrap();
    let opening = categories
        .iter()
        .find(|row| row["name"] == "Opening messages")
        .unwrap();
    assert_eq!(opening["tokens"], 1);

    let mut legacy = snapshot.clone();
    let legacy_fields = legacy.as_object_mut().unwrap();
    legacy_fields.remove("launch_fingerprint");
    legacy_fields.insert("setup_complete".into(), json!(true));
    conn.execute(
        "INSERT INTO startup_baselines(snapshot) VALUES (?1)",
        [legacy.to_string()],
    )
    .unwrap();
    assert!(
        fixture
            .output(&["startup", "show", "4"])
            .contains("Verified hi · setup incomplete")
    );
    let compare = fixture.run(&["startup", "compare", "1", "4"]);
    assert!(!compare.status.success());
    assert!(String::from_utf8_lossy(&compare.stderr).contains("requires recorded launch settings"));

    legacy.as_object_mut().unwrap().remove("control");
    conn.execute(
        "INSERT INTO startup_baselines(snapshot) VALUES (?1)",
        [legacy.to_string()],
    )
    .unwrap();
    assert!(
        fixture
            .output(&["startup", "show", "5"])
            .contains("Control prompt unverified")
    );
    let compare = fixture.run(&["startup", "compare", "1", "5"]);
    assert!(!compare.status.success());
    assert!(String::from_utf8_lossy(&compare.stderr).contains("requires two verified hi controls"));

    let mut missing = snapshot.clone();
    missing["categories"]
        .as_array_mut()
        .unwrap()
        .retain(|category| category["name"] != "MCP tools");
    conn.execute(
        "INSERT INTO startup_baselines(snapshot) VALUES (?1)",
        [missing.to_string()],
    )
    .unwrap();
    for (before, after) in [("1", "6"), ("6", "1")] {
        let output = fixture.output(&["startup", "compare", before, after]);
        let mcp = output
            .lines()
            .find(|line| line.starts_with("MCP tools"))
            .unwrap();
        assert!(mcp.contains("No data") && mcp.ends_with('—'), "{mcp}");
        assert!(output.contains("First input (reported)  +0"));
    }

    let mut observed_zero = snapshot;
    let mcp = observed_zero["categories"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|category| category["name"] == "MCP tools")
        .unwrap();
    let original = mcp["tokens"].as_i64().unwrap();
    mcp["tokens"] = json!(0);
    conn.execute(
        "INSERT INTO startup_baselines(snapshot) VALUES (?1)",
        [observed_zero.to_string()],
    )
    .unwrap();
    let output = fixture.output(&["startup", "compare", "1", "7"]);
    let mcp = output
        .lines()
        .find(|line| line.starts_with("MCP tools"))
        .unwrap();
    assert!(
        !mcp.contains("No data") && mcp.ends_with(&format!("-{original}")),
        "{mcp}"
    );
}

#[test]
fn a_control_requires_one_plain_hi_at_the_start_of_a_fresh_journal() {
    let fixture = Fixture::new();
    for (id, prompt, inherited, turns) in [
        ("normal", "Inspect the entire test log", false, 1),
        ("padded", "hi \n  ", false, 1),
        ("inherited", "hi", true, 1),
        ("replayed", "hi", false, 2),
    ] {
        let mut records = vec![codex(
            "session_meta",
            json!({
                "cwd":"/fixtures/control", "base_instructions":"Fixture setup",
                "parent_thread_id":inherited.then_some("original")
            }),
        )];
        records.extend((0..turns).map(|turn| codex("turn_context", json!({"turn_id":turn}))));
        records.extend([
            codex(
                "response_item",
                json!({
                    "type":"message","role":"user","content":[{"type":"input_text","text":prompt}]
                }),
            ),
            codex_usage(200, 200),
        ]);
        fixture.journal(&format!(".codex/sessions/rollout-{id}.jsonl"), &records);
        let result = fixture.run(&[
            "startup",
            "capture",
            "codex",
            "--session",
            &format!("rollout-{id}"),
        ]);
        assert!(!result.status.success());
        assert!(String::from_utf8_lossy(&result.stderr).contains("single plain hi"));
    }
    assert!(
        fixture
            .output(&["startup", "list"])
            .contains("No startup baselines")
    );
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

#[test]
fn a_rewrite_with_preserved_mtime_replaces_cached_usage() {
    let fixture = Fixture::new();
    let relative = ".claude/projects/demo/abcd.jsonl";
    let path = fixture.journal(relative, &[claude_usage("same", 10, 1)]);
    assert_eq!(indexed_count(&fixture), 1);
    let before = fs::metadata(&path).unwrap();

    fixture.journal(relative, &[claude_usage("same", 60, 1)]);
    OpenOptions::new()
        .write(true)
        .open(&path)
        .unwrap()
        .set_times(FileTimes::new().set_modified(before.modified().unwrap()))
        .unwrap();
    let after = fs::metadata(&path).unwrap();
    assert_eq!(before.len(), after.len());
    assert_eq!(before.modified().unwrap(), after.modified().unwrap());
    assert_eq!(indexed_count(&fixture), 1);

    let input: i64 = fixture
        .index()
        .query_row("SELECT input FROM requests", [], |row| row.get(0))
        .unwrap();
    assert_eq!(input, 75);
}

#[test]
fn a_growing_journal_reuses_no_counters_from_a_rewritten_prefix() {
    let fixture = Fixture::new();
    let relative = ".claude/projects/demo/abcd.jsonl";
    let path = fixture.journal(relative, &[claude_usage("first", 10, 1)]);
    assert_eq!(indexed_count(&fixture), 1);
    let before = fs::metadata(&path).unwrap();

    fixture.journal(
        relative,
        &[claude_usage("first", 60, 1), claude_usage("second", 100, 1)],
    );
    assert!(fs::metadata(path).unwrap().len() > before.len());
    assert_eq!(indexed_count(&fixture), 2);

    let first: i64 = fixture
        .index()
        .query_row(
            "SELECT input FROM requests ORDER BY offset LIMIT 1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(first, 75);
}

#[test]
fn antigravity_journals_index_steps_revisions_and_complete_lines() {
    let fixture = Fixture::new();
    let conversation = "12345678-9012-3456-7890-123456789012";
    let logs = format!(".gemini/antigravity-cli/brain/{conversation}/.system_generated/logs");
    let relative = format!("{logs}/transcript_full.jsonl");
    let step = |index, uncached, cached, output| {
        json!({
            "type":"PLANNER_RESPONSE", "status":"DONE", "step_index":index,
            "created_at":"2026-07-20T12:00:00Z", "model":"local-model",
            "input_tokens":uncached, "cache_read_tokens":cached, "output_tokens":output
        })
    };
    let mut first = step(2, 14, 9, 7);
    first["tool_calls"] = json!([{"name":"read_file","args":{"Path":"private-tool-argument"}}]);
    let private = "PRIVATE_AUTHORED_PROMPT_473947";
    let prompt = json!({"type":"USER_INPUT","source":"USER_EXPLICIT","status":"DONE","step_index":0,
        "created_at":"2026-07-20T11:59:59Z","content":format!("<USER_REQUEST>{private}</USER_REQUEST><ADDITIONAL_METADATA>private-metadata</ADDITIONAL_METADATA>")});
    let path = fixture.journal(
        &relative,
        &[prompt, first.clone(), first.clone(), step(5, 28, 12, 4)],
    );
    fixture.journal(&format!("{logs}/transcript.jsonl"), &[step(8, 999, 0, 3)]);
    fixture.journal(
        &relative.replace(conversation, "not-a-conversation"),
        &[step(1, 900, 0, 1)],
    );
    let mut file = OpenOptions::new().append(true).open(&path).unwrap();
    writeln!(file, "malformed").unwrap();
    write!(file, "{}", step(9, 7, 0, 2)).unwrap();
    let review = || -> Value {
        serde_json::from_str(&fixture.output(&[
            "review",
            "--since",
            "1d",
            "--until",
            "2026-07-20T13:00:00Z",
            "--json",
        ]))
        .unwrap()
    };
    let before = review();
    assert_eq!(before["journal_roots_seen"], 1);
    assert_eq!(before["unreadable_during_refresh"], 0);
    assert_eq!(before["bad_records_in_active_journals"], 1);
    assert_eq!(before["clients"]["antigravity"]["usage"]["requests"], 2);
    assert_eq!(
        before["clients"]["antigravity"]["usage"]["input_tokens"],
        63
    );
    assert_eq!(
        before["clients"]["antigravity"]["usage"]["cache_read_tokens"],
        21
    );
    assert_eq!(
        before["clients"]["antigravity"]["usage"]["output_tokens"],
        11
    );
    assert!(
        fixture
            .output(&["list", "--all", "--client", "antigravity"])
            .contains("Antigravity CLI")
    );
    let shown = fixture.output(&[
        "show",
        &format!("antigravity:{conversation}"),
        "--request",
        "1",
    ]);
    assert!(shown.contains("Reported input  23"));
    writeln!(file).unwrap();
    writeln!(file, "{}", step(2, 12, 8, 5)).unwrap();
    drop(file);
    let amended = review();
    assert_eq!(amended["clients"]["antigravity"]["usage"]["requests"], 3);
    assert_eq!(
        amended["clients"]["antigravity"]["usage"]["input_tokens"],
        67
    );
    let db = fixture.index();
    let files = fs::read(fixture.0.join(".toolbelt/lens/index.sqlite3")).unwrap();
    assert!(
        !files
            .windows(private.len())
            .any(|bytes| bytes == private.as_bytes())
    );
    assert_eq!(
        db.query_row(
            "SELECT input FROM requests WHERE sample='step:2'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        20
    );
    assert!(
        fixture
            .run(&["record", "antigravity"])
            .status
            .code()
            .is_some_and(|code| code != 0)
    );
    assert!(!fixture.0.join(".toolbelt/lens/index.sqlite3.time").exists());
    fixture.journal(&relative, &[step(12, 11, 0, 2)]);
    let replaced = review();
    assert_eq!(replaced["clients"]["antigravity"]["usage"]["requests"], 1);
    assert_eq!(
        replaced["clients"]["antigravity"]["usage"]["input_tokens"],
        11
    );
}

const CHECKPOINTED: &str = "12345678-9012-3456-7890-123456789012";

/// Two planner steps, a compaction, and one more planner step.
fn antigravity_with_a_checkpoint(fixture: &Fixture) {
    let step = |index: i64, kind: &str, status: &str, text: &str, input: i64| {
        json!({
            "type":kind, "source":"SYSTEM", "status":status, "step_index":index,
            "created_at":format!("2026-07-20T12:00:{index:02}Z"), "content":text,
            "model":(kind == "PLANNER_RESPONSE").then_some("local-model"),
            "input_tokens":input, "cache_read_tokens":0, "output_tokens":4,
        })
    };
    let user = |index: i64, text: &str| {
        json!({
            "type":"USER_INPUT", "source":"USER_EXPLICIT", "status":"DONE", "step_index":index,
            "created_at":format!("2026-07-20T12:00:{index:02}Z"),
            "content":format!("<USER_REQUEST>{text}</USER_REQUEST>"),
        })
    };
    fixture.journal(
        &format!(".gemini/antigravity-cli/brain/{CHECKPOINTED}/.system_generated/logs/transcript_full.jsonl"),
        &[
            user(0, "Water the orchard"),
            step(1, "PLANNER_RESPONSE", "DONE", "Started", 400),
            step(2, "CHECKPOINT", "RUNNING", "Unfinished summary", 410),
            step(3, "PLANNER_RESPONSE", "DONE", "Still going", 500),
            user(4, "Then prune it"),
            step(5, "CHECKPOINT", "DONE", "Water the orchard, then prune it", 520),
            step(6, "PLANNER_RESPONSE", "DONE", "Pruning", 60),
        ],
    );
}

#[test]
fn antigravity_checkpoints_appear_as_compactions_with_their_summary() {
    let fixture = Fixture::new();
    antigravity_with_a_checkpoint(&fixture);
    let review: Value = serde_json::from_str(&fixture.output(&[
        "review",
        "--since",
        "1d",
        "--until",
        "2026-07-20T13:00:00Z",
        "--json",
    ]))
    .unwrap();
    let facts = &review["clients"]["antigravity"];
    assert_eq!(facts["compaction_markers"], 1);
    assert_eq!(facts["usage"]["requests"], 3);
    assert_eq!(facts["usage"]["input_tokens"], 960);
    assert_eq!(facts["usage"]["output_tokens"], 12);

    let (_server, port, addr) = watch(&fixture);
    let session = dashboard_json(port, &addr, &format!("/api/session?id={CHECKPOINTED}"));
    assert_eq!(session["observedCompactions"], 1);
    assert_eq!(session["compactions"], json!([2]));
    let requests = session["requests"].as_array().unwrap();
    assert_eq!(requests.len(), 3);
    assert_eq!(requests[1]["input"], 500);
    assert!(requests[1]["boundary"].is_null());
    assert_eq!(requests[1]["ctx"]["tokens"]["summary"], 0);
    assert_eq!(requests[2]["input"], 60);
    assert_eq!(requests[2]["boundary"], "compaction");
    // The summary replaces everything recorded before the checkpoint.
    let after = &requests[2]["ctx"]["tokens"];
    assert!(after["summary"].as_i64().unwrap() > 0);
    assert_eq!(after["prompt"], 0);
    assert_eq!(after["assistant"], 0);
    let timing = dashboard_json(port, &addr, &format!("/api/timing?id={CHECKPOINTED}"));
    let marks: Vec<_> = timing["events"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|event| event["kind"] == "Compaction")
        .collect();
    assert_eq!(marks.len(), 1, "{timing}");
}

#[test]
fn an_index_without_checkpoint_markers_gains_them_once() {
    let fixture = Fixture::new();
    antigravity_with_a_checkpoint(&fixture);
    fixture.journal(
        ".claude/projects/demo/abcd.jsonl",
        &[claude_usage("same", 10, 1)],
    );
    assert_eq!(indexed_count(&fixture), 4);
    // Lens 0.5.0 wrote neither the column nor the markers. The changed input
    // shows which journals are read again.
    let old = fixture.index();
    old.execute_batch(
        "ALTER TABLE sessions DROP COLUMN reader;
         DELETE FROM compactions;
         UPDATE requests SET input = 900;
         INSERT INTO startup_baselines (id, snapshot) VALUES (7, '{\"old_schema\":true}');",
    )
    .unwrap();
    drop(old);

    let inputs = |client: &str| -> i64 {
        fixture
            .index()
            .query_row(
                "SELECT sum(r.input) FROM requests r JOIN sessions s ON s.key = r.session
                  WHERE s.client = ?1",
                [client],
                |row| row.get(0),
            )
            .unwrap()
    };
    let markers = || -> i64 {
        fixture
            .index()
            .query_row("SELECT count(*) FROM compactions", [], |row| row.get(0))
            .unwrap()
    };
    assert_eq!(indexed_count(&fixture), 4);
    assert_eq!(markers(), 1);
    assert_eq!(inputs("antigravity"), 960);
    assert_eq!(inputs("claude"), 900);
    let db = fixture.index();
    let version: i64 = db
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(version, 4);
    let baseline: String = db
        .query_row(
            "SELECT snapshot FROM startup_baselines WHERE id = 7",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(baseline, "{\"old_schema\":true}");

    // The next refresh leaves the current journal alone.
    db.execute_batch("UPDATE requests SET input = 900;")
        .unwrap();
    assert_eq!(indexed_count(&fixture), 4);
    assert_eq!(inputs("antigravity"), 2700);

    // After a downgrade, 0.5.0 can index the journal again without markers.
    // It does not know the column, so the default asks for another read.
    db.execute_batch("DELETE FROM compactions; UPDATE sessions SET reader = 0;")
        .unwrap();
    assert_eq!(indexed_count(&fixture), 4);
    assert_eq!(markers(), 1);
    assert_eq!(inputs("claude"), 900);
}

#[test]
fn gemini_formats_share_full_ids_and_report_only_native_usage() {
    let fixture = Fixture::new();
    let chats = ".gemini/tmp/project/chats";
    let header = |id: &str| {
        json!({"sessionId":id,"projectHash":"example","kind":"main",
        "startTime":"2026-07-20T11:58:00Z"})
    };
    let turn = |id: &str, input, cache, output, thoughts| {
        json!({"id":id,"type":"gemini",
        "model":"gemini-fixture","timestamp":"2026-07-20T12:00:00Z",
        "tokens":{"input":input,"cached":cache,"output":output,"thoughts":thoughts,"tool":4,"total":input+output+thoughts+4}})
    };
    // When Gemini resumes a legacy document, both .json and its new .jsonl can remain.
    let shared = "12345678-9012-3456-7890-123456789012";
    let mut old = header(shared);
    old["messages"] = json!([turn("old", 1500, 10, 8, 3)]);
    fixture.journal(&format!("{chats}/session-migrated.json"), &[old]);
    let path = fixture.journal(
        &format!("{chats}/session-migrated.jsonl"),
        &[
            header(shared),
            turn("a", 39, 3, 5, 2),
            turn("a", 23, 9, 5, 2),
            json!({"id":"b","type":"gemini","toolCalls":[{"id":"call","name":"read"}]}),
        ],
    );
    let mut legacy = header("12345678-different-id");
    legacy["messages"] = json!([turn("legacy", 14, 2, 4, 1)]);
    let legacy_file = fixture.journal(&format!("{chats}/session-legacy.json"), &[]);
    fs::write(&legacy_file, serde_json::to_string_pretty(&legacy).unwrap()).unwrap();
    let command = json!({"id":"command","type":"user",
        "timestamp":"2026-05-01T00:00:00Z","content":"synthetic-command"});
    fixture.journal(
        &format!("{chats}/session-command.jsonl"),
        &[header("command-only"), command],
    );
    let mut child = header("subagent");
    child["kind"] = json!("subagent");
    fixture.journal(
        &format!("{chats}/session-child.jsonl"),
        &[child, turn("child", 100, 8, 1, 0)],
    );
    fixture.journal(
        &format!("{chats}/nested/session-ignored.jsonl"),
        &[header("nested")],
    );
    let ag = format!(
        ".gemini/antigravity-cli/brain/{shared}/.system_generated/logs/transcript_full.jsonl"
    );
    fixture.journal(&ag, &[json!({"type":"PLANNER_RESPONSE","status":"DONE","step_index":1,
        "created_at":"2026-07-20T12:00:00Z","input_tokens":14,"cache_read_tokens":9,"output_tokens":7})]);
    fs::write(
        fixture.0.join(".gemini/tmp/project/.project_root"),
        "/fixtures/gemini\n",
    )
    .unwrap();
    let partial = turn("c", 53, 5, 11, 0);
    append(&path, &partial.to_string());
    let review = || -> Value {
        serde_json::from_str(&fixture.output(&[
            "review",
            "--since",
            "1d",
            "--until",
            "2026-07-20T13:00:00Z",
            "--json",
        ]))
        .unwrap()
    };
    let initial = review();
    assert_eq!(initial["unreadable_during_refresh"], 0);
    assert_eq!(initial["journal_roots_seen"], 2);
    assert_eq!(
        initial["journal_files_seen_by_client"],
        json!({"antigravity":1,"gemini":3})
    );
    let facts = &initial["clients"]["gemini"];
    assert_eq!(facts["journals"], 2);
    assert_eq!(facts["usage"]["requests"], 2);
    assert_eq!(facts["usage"]["input_tokens"], 37);
    assert_eq!(facts["usage"]["cache_read_tokens"], 11);
    assert_eq!(facts["usage"]["output_tokens"], 12);
    assert_eq!(
        initial["clients"]["antigravity"]["usage"]["input_tokens"],
        23
    );
    let list = fixture.output(&["list", "--all", "--client", "gemini"]);
    assert!(list.contains("Gemini CLI"));
    assert!(
        fixture
            .output(&["show", &format!("gemini:{shared}"), "--request", "1"])
            .contains("Reported input  23")
    );
    assert!(
        fixture
            .output(&["show", "gemini:command-only"])
            .contains("no usable model usage counters")
    );
    let db = fixture.index();
    let cwd: String = db
        .query_row(
            "SELECT cwd FROM sessions WHERE key=?1",
            [format!("gemini:{shared}")],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(cwd, "/fixtures/gemini");
    append(&path, "\n");
    append(
        &path,
        &format!(
            "{}\n",
            json!({"id":"a","type":"gemini","model":"gemini-fixture"})
        ),
    );
    let amended = review();
    assert_eq!(amended["clients"]["gemini"]["usage"]["requests"], 2);
    assert_eq!(amended["clients"]["gemini"]["usage"]["input_tokens"], 67);
    fs::write(&legacy_file, "{").unwrap();
    let partial_legacy = review();
    assert_eq!(partial_legacy["unreadable_during_refresh"], 1);
    assert_eq!(
        partial_legacy["clients"]["gemini"]["usage"]["input_tokens"],
        67
    );
    append(&path, &format!("{}\n", turn("d", 66, 4, 3, 0)));
    {
        let (_server, port, address) = watch(&fixture);
        let id = format!("gemini%3A{shared}");
        let session = dashboard_json(port, &address, &format!("/api/session?id={id}"));
        assert_eq!(session["membership"], "unavailable");
        assert_eq!(session["gaps"]["unavailable"], true);
        let context = dashboard_json(port, &address, &format!("/api/context?id={id}&n=2"));
        assert_eq!(context["membership"], "unavailable");
        assert_eq!(context["change"]["reportedDelta"], 13);
        assert!(context["change"].get("categoryDeltas").is_none());
    }
    let rejected = fixture.run(&["record", "gemini"]);
    assert!(!rejected.status.success());
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("journal indexing only"));
}

#[test]
fn gemini_home_override_includes_the_native_macos_sandbox_cache() {
    let fixture = Fixture::new();
    for (directory, id) in [
        (".gemini", "default-home"),
        ("custom/.gemini", "regular"),
        ("custom/.cache/.gemini", "sandboxed"),
    ] {
        fixture.journal(
            &format!("{directory}/tmp/project/chats/session-fixture.jsonl"),
            &[json!({"sessionId":id,"projectHash":"example"})],
        );
    }
    let output = fixture
        .command()
        .env("GEMINI_CLI_HOME", fixture.0.join("custom"))
        .args(["review", "--since", "7d", "--json"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let review: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(review["journal_roots_seen"], 2);
    assert_eq!(review["journal_files_seen_by_client"]["gemini"], 2);
    assert!(review["clients"].get("gemini").is_none());
    let db = fixture.index();
    let mut keys = db.prepare("SELECT key FROM sessions ORDER BY key").unwrap();
    let ids = keys
        .query_map([], |r| r.get::<_, String>(0))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(ids, ["gemini:regular", "gemini:sandboxed"]);
}

#[test]
fn an_existing_index_gains_revision_stamps_and_keeps_saved_controls() {
    let fixture = Fixture::new();
    fixture.journal(
        ".claude/projects/demo/abcd.jsonl",
        &[claude_usage("same", 10, 1)],
    );
    assert_eq!(indexed_count(&fixture), 1);
    let old = fixture.index();
    old.execute_batch(
        "PRAGMA user_version = 1;
         ALTER TABLE sessions DROP COLUMN changed_at_ns;
         UPDATE requests SET input = 900;
         INSERT INTO startup_baselines (id, snapshot) VALUES (7, '{\"old_schema\":true}');",
    )
    .unwrap();
    drop(old);

    assert_eq!(indexed_count(&fixture), 1);
    let db = fixture.index();
    let version: i64 = db
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    let stamp: i64 = db
        .query_row("SELECT changed_at_ns FROM sessions", [], |row| row.get(0))
        .unwrap();
    let baseline: String = db
        .query_row(
            "SELECT snapshot FROM startup_baselines WHERE id = 7",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let input: i64 = db
        .query_row("SELECT input FROM requests", [], |row| row.get(0))
        .unwrap();
    assert_eq!(version, 4);
    assert!(stamp > 0);
    assert_eq!(input, 25);
    assert_eq!(baseline, "{\"old_schema\":true}");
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

/// One dated Claude record. `minute` counts from noon on 2026-07-20.
fn claude_at(minute: u32, mut record: Value) -> Value {
    record["timestamp"] = json!(format!(
        "2026-07-20T{:02}:{:02}:00Z",
        12 + minute / 60,
        minute % 60
    ));
    record
}

fn claude_request(minute: u32, id: &str, input: i64, stop: &str, content: Value) -> Value {
    claude_at(
        minute,
        json!({
            "type":"assistant", "cwd":"/fixtures/orchard", "requestId":id,
            "message":{
                "id":id, "model":"claude-fixture", "stop_reason":stop, "content":content,
                "usage":{"input_tokens":input, "cache_read_input_tokens":0,
                    "cache_creation_input_tokens":0, "output_tokens":10},
            }
        }),
    )
}

fn claude_user(minute: u32, content: Value) -> Value {
    claude_at(
        minute,
        json!({"type":"user", "message":{"role":"user","content":content}}),
    )
}

fn tool_use(id: &str, name: &str, input: Value) -> Value {
    json!({"type":"tool_use","id":id,"name":name,"input":input})
}

fn tool_result(id: &str, text: &str, failed: bool) -> Value {
    json!({"type":"tool_result","tool_use_id":id,"content":text,"is_error":failed})
}

/// Three prompts, a pause, a compaction inside the second one, a background
/// task and an interruption, with invented contents.
fn orchard_journal() -> Vec<Value> {
    let mut task = claude_user(
        100,
        json!("<task-notification><summary>The export finished</summary></task-notification>"),
    );
    task["origin"] = json!({"kind":"task-notification"});
    vec![
        claude_user(0, json!("Read the harvest log")),
        claude_request(
            1,
            "r1",
            1_000,
            "tool_use",
            json!([
                tool_use("c1", "Bash", json!({"command":"git status"})),
                tool_use(
                    "c2",
                    "Read",
                    json!({"file_path":"/fixtures/orchard/log.ts"})
                ),
            ]),
        ),
        claude_user(2, json!([tool_result("c1", "three trees changed", false)])),
        claude_user(3, json!([tool_result("c2", "no such file", true)])),
        claude_request(
            4,
            "r2",
            1_200,
            "end_turn",
            json!([{"type":"text","text":"Which log do you mean?"}]),
        ),
        // 40 minutes later: a long pause.
        claude_user(44, json!("The one from Monday")),
        claude_request(
            45,
            "r3",
            1_400,
            "tool_use",
            json!([tool_use(
                "c3",
                "mcp__tracker__get_issue",
                json!({"id":"T-1"})
            )]),
        ),
        claude_user(46, json!([tool_result("c3", "a ripe apple", false)])),
        claude_at(
            47,
            json!({"type":"system","subtype":"compact_boundary","content":"Conversation compacted"}),
        ),
        claude_request(
            48,
            "r4",
            300,
            "end_turn",
            json!([{"type":"text","text":"Counted the apples."}]),
        ),
        task,
        claude_request(
            101,
            "r5",
            500,
            "tool_use",
            json!([tool_use("c4", "Bash", json!({"command":"ls"}))]),
        ),
        claude_user(102, json!("[Request interrupted by user]")),
    ]
}

#[test]
fn story_splits_a_session_into_iterations_with_pauses_and_compactions() {
    let fixture = Fixture::new();
    fixture.journal(".claude/projects/demo/orchard.jsonl", &orchard_journal());
    let (_server, port, address) = watch(&fixture);
    let story = dashboard_json(port, &address, "/api/story?id=claude%3Aorchard");

    let iterations = story["iterations"].as_array().unwrap();
    let field = |name: &str| {
        iterations
            .iter()
            .map(|i| i[name].clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(field("from"), [0, 2, 4]);
    assert_eq!(field("to"), [1, 3, 4]);
    assert_eq!(field("by"), ["you", "you", "task"]);
    assert_eq!(field("state"), ["asked", "done", "stopped"]);
    assert_eq!(
        field("text"),
        [
            "Read the harvest log",
            "The one from Monday",
            "The export finished"
        ]
    );
    assert_eq!(iterations[1]["outcome"], "Counted the apples.");
    // The pause is the time between two iterations; the page compares it with
    // the threshold that Overview uses for idle time.
    let gap = iterations[1]["at"].as_i64().unwrap() - iterations[0]["end"].as_i64().unwrap();
    assert_eq!(gap, 40 * 60_000);
    assert_eq!(story["idleGapMs"], 15 * 60_000);

    // The compaction belongs to the request after it.
    assert_eq!(story["cuts"], json!([3]));
    let requests = story["requests"].as_array().unwrap();
    let inputs: Vec<i64> = requests.iter().map(|r| r[1].as_i64().unwrap()).collect();
    assert_eq!(inputs, [1_000, 1_200, 1_400, 300, 500]);
    for request in requests {
        let split: i64 = request[4]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_i64().unwrap())
            .sum();
        assert_eq!(split, request[1].as_i64().unwrap());
    }

    let calls = story["calls"].as_array().unwrap();
    let call = |name: &str| calls.iter().map(|c| c[name].clone()).collect::<Vec<_>>();
    assert_eq!(call("to"), ["shell", "files", "apps", "shell"]);
    assert_eq!(call("request"), [0, 0, 2, 4]);
    assert_eq!(
        call("failed"),
        [json!(false), json!(true), json!(false), Value::Null]
    );
    assert_eq!(call("took")[..2], [json!(60_000), json!(120_000)]);
    assert_eq!(calls[0]["target"], "git status");
    assert_eq!(calls[2]["target"], "tracker · get_issue");
    // Results stay until the compaction: c1 is read by requests 2 and 3.
    assert_eq!(
        (&calls[0]["in"], &calls[0]["reads"]),
        (&json!(1), &json!(2))
    );
    // The compaction dropped this one before the model could read it.
    assert_eq!(
        (&calls[2]["in"], &calls[2]["reads"]),
        (&Value::Null, &json!(0))
    );
    assert_eq!(http_get(port, &address, "/api/story").0, 400);
    assert_eq!(http_get(port, &address, "/api/story?id=nope").0, 404);
}

#[test]
fn home_totals_agree_with_the_session_list_and_the_story() {
    let fixture = Fixture::new();
    fixture.journal(".claude/projects/demo/orchard.jsonl", &orchard_journal());
    let (_server, port, address) = watch(&fixture);
    let home = dashboard_json(port, &address, "/api/home?period=all");
    let session = &home["sessions"][0];
    let fields = home["slotFields"].as_array().unwrap();
    let sum = |name: &str| -> i64 {
        let column = fields.iter().position(|f| f == name).unwrap();
        session["slots"]
            .as_array()
            .unwrap()
            .iter()
            .map(|slot| slot[column].as_i64().unwrap())
            .sum()
    };
    let story = dashboard_json(port, &address, "/api/story?id=claude%3Aorchard");
    let burned: i64 = story["requests"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r[1].as_i64().unwrap())
        .sum();
    assert_eq!(burned, 4_400);
    assert_eq!(session["total"], burned);
    assert_eq!(sum("burn"), burned);
    assert_eq!(sum("requests"), 5);
    assert_eq!(sum("cuts"), 1);
    // Three and three minutes of work; both long pauses are left out.
    assert_eq!(sum("active"), 6 * 60_000);
    assert_eq!(session["curve"], json!([1_000, 1_400, 500]));
    assert_eq!(session["firstCut"], 3);
    // The invented session is older than a week.
    let week = dashboard_json(port, &address, "/api/home?period=7d");
    assert_eq!(week["sessions"], json!([]));
}

fn call_of(port: u16, address: &str, session: &str, target: &str) -> Value {
    let story = dashboard_json(port, address, &format!("/api/story?id={session}"));
    let calls = story["calls"].as_array().unwrap();
    let call = calls.iter().find(|c| c["target"] == target).unwrap();
    let key = call["key"].as_str().unwrap();
    dashboard_json(port, address, &format!("/api/call?id={session}&call={key}"))
}

#[test]
fn an_opened_call_shows_its_text_masked_and_leaves_no_copy() {
    let fixture = Fixture::new();
    // Built from parts, so that no scanner takes this file for a leak.
    let secret = format!("{}{}", "ghp_", "aB3dE5fG7hJ9kL1mN2pQ4rS6tU8vW0xY9z");
    let mut journal = orchard_journal();
    journal[1]["message"]["content"][0]["input"] =
        json!({"command": format!("GH_TOKEN={secret} git status"), "description":"Look"});
    journal[2]["message"]["content"][0]["content"] = json!([{"type":"text","text": format!("three trees\npassword: plumtree {secret}")},
            {"type":"image","source":{"data":"AAAA"}}]);
    let path = fixture.journal(".claude/projects/demo/orchard.jsonl", &journal);
    let before = std::fs::read(&path).unwrap();
    let (_server, port, address) = watch(&fixture);
    let call = call_of(port, &address, "claude%3Aorchard", "git status");
    let input = call["input"]["text"].as_str().unwrap();
    let output = call["output"]["text"].as_str().unwrap();
    assert!(
        input.starts_with("command: GH_TOKEN=█") && input.contains("git status"),
        "{input}"
    );
    assert!(output.starts_with("three trees\npassword: █"), "{output}");
    assert!(output.ends_with("[Picture. Lens does not show it.]"));
    assert_eq!(
        (&call["input"]["hidden"], &call["output"]["hidden"]),
        (&json!(1), &json!(2))
    );
    assert!(!call.to_string().contains(&secret[4..20]));

    // Nothing of it stays: neither in the log nor in the index.
    settled_home(port, &address);
    assert_eq!(std::fs::read(&path).unwrap(), before);
    for entry in std::fs::read_dir(
        fixture
            .index()
            .path()
            .map(Path::new)
            .unwrap()
            .parent()
            .unwrap(),
    )
    .unwrap()
    .flatten()
    .filter(|entry| entry.path().is_file())
    {
        let stored = std::fs::read(entry.path()).unwrap();
        let text = String::from_utf8_lossy(&stored);
        assert!(!text.contains("three trees") && !text.contains("plumtree"));
    }

    // A call without a result has no output; an unknown call is an error.
    let open = call_of(port, &address, "claude%3Aorchard", "ls");
    assert_eq!(
        (&open["input"]["text"], &open["output"]),
        (&json!("ls"), &Value::Null)
    );
    let missing = http_get(port, &address, "/api/call?id=claude%3Aorchard&call=nope");
    assert_eq!(missing.0, 404);
    // Another site cannot reach it through a name that points here.
    assert_eq!(
        http_get(
            port,
            "evil.example",
            "/api/call?id=claude%3Aorchard&call=nope"
        )
        .0,
        403
    );
}

/// A subagent log next to the orchard session. `name` is its file name.
fn orchard_subagent(fixture: &Fixture, name: &str, started_by: Option<&str>, lines: &[Value]) {
    let lines: Vec<Value> = lines
        .iter()
        .map(|line| {
            let mut line = line.clone();
            line["isSidechain"] = json!(true);
            line
        })
        .collect();
    let base = ".claude/projects/demo/orchard/subagents";
    let path = fixture.journal(&format!("{base}/agent-{name}.jsonl"), &lines);
    let mut meta = json!({"agentType":"Explore","description":"Look for ripe plums"});
    if let Some(id) = started_by {
        meta["toolUseId"] = json!(id);
    }
    fs::write(path.with_extension("meta.json"), meta.to_string()).unwrap();
}

#[test]
fn subagents_grow_every_total_by_the_same_amount() {
    let fixture = Fixture::new();
    fixture.journal(".claude/projects/demo/orchard.jsonl", &orchard_journal());
    orchard_subagent(
        &fixture,
        "a1",
        Some("c4"),
        &[
            claude_user(101, json!("Look for ripe plums")),
            claude_request(
                101,
                "s1",
                700,
                "tool_use",
                json!([tool_use("d1", "Grep", json!({"pattern":"plum"}))]),
            ),
            claude_user(102, json!([tool_result("d1", "one plum", true)])),
            claude_request(
                103,
                "s2",
                900,
                "end_turn",
                json!([{"type":"text","text":"One."}]),
            ),
        ],
    );
    // A copy of a request of the main log is counted once.
    orchard_subagent(
        &fixture,
        "a2",
        None,
        &[
            claude_request(1, "r1", 1_000, "end_turn", json!([])),
            claude_request(104, "s3", 50, "end_turn", json!([])),
        ],
    );
    let (_server, port, address) = watch(&fixture);

    // The first page already includes them, before calls are known.
    let first = dashboard_json(port, &address, "/api/home?period=all");
    let burn = |home: &Value| -> (i64, i64) {
        home["sessions"][0]["slots"]
            .as_array()
            .unwrap()
            .iter()
            .fold((0, 0), |(burn, sub), slot| {
                (
                    burn + slot[1].as_i64().unwrap(),
                    sub + slot[7].as_i64().unwrap(),
                )
            })
    };
    assert_eq!(burn(&first), (4_400 + 1_650, 1_650));
    let home = settled_home(port, &address);
    assert_eq!(burn(&home), (6_050, 1_650));
    assert_eq!(home["sessions"][0]["total"], 6_050);
    let rows = home["sessions"][0]["facts"]["rows"].as_array().unwrap();
    let sum = |from: usize, to: usize| -> i64 {
        rows.iter()
            .flat_map(|row| &row.as_array().unwrap()[from..to])
            .map(|v| v.as_i64().unwrap())
            .sum()
    };
    assert_eq!([sum(1, 2), sum(2, 3), sum(3, 4)], [3, 5, 2]);
    assert_eq!(sum(5, 15), 6_050);

    let story = dashboard_json(port, &address, "/api/story?id=claude%3Aorchard");
    let agents = story["agents"].as_array().unwrap();
    assert_eq!(agents.len(), 2);
    assert_eq!(agents[0]["kind"], "Explore");
    let parent = story["calls"].as_array().unwrap().last().unwrap();
    assert_eq!(agents[0]["parent"], parent["key"]);
    assert_eq!(agents[1]["parent"], Value::Null);
    let total: i64 = story["requests"]
        .as_array()
        .unwrap()
        .iter()
        .chain(
            agents
                .iter()
                .flat_map(|a| a["requests"].as_array().unwrap()),
        )
        .map(|request| request[1].as_i64().unwrap())
        .sum();
    assert_eq!(total, 6_050);

    // Its call opens from its own log.
    let key = agents[0]["calls"][0]["key"].as_str().unwrap();
    let call = dashboard_json(
        port,
        &address,
        &format!("/api/call?id=claude%3Aorchard&call={key}"),
    );
    assert_eq!(call["input"]["text"], "plum");
    assert_eq!(call["output"]["text"], "one plum");
}

/// Home after every journal of the period has been read.
fn settled_home(port: u16, address: &str) -> Value {
    for _ in 0..200 {
        let facts = dashboard_json(port, address, "/api/facts?period=all");
        if facts["pending"] == 0 {
            return dashboard_json(port, address, "/api/home?period=all&settled=1");
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    panic!("the journals were not read in time");
}

#[test]
fn home_counts_calls_and_failures_like_the_story_and_stores_only_numbers() {
    let fixture = Fixture::new();
    fixture.journal(".claude/projects/demo/orchard.jsonl", &orchard_journal());
    let (_server, port, address) = watch(&fixture);
    let first = dashboard_json(port, &address, "/api/home?period=all");
    assert_eq!(first["pending"], 1);
    assert_eq!(first["sessions"][0]["facts"], Value::Null);

    let home = settled_home(port, &address);
    assert_eq!(home["pending"], 0);
    let session = &home["sessions"][0];
    assert_eq!(session["facts"]["calls"], true);
    let rows = session["facts"]["rows"].as_array().unwrap();
    let sum = |from: usize, to: usize| -> i64 {
        rows.iter()
            .flat_map(|row| &row.as_array().unwrap()[from..to])
            .map(|v| v.as_i64().unwrap())
            .sum()
    };
    assert_eq!(
        home["factFields"],
        json!(["its", "calls", "failed", "judged"])
    );
    assert_eq!([sum(1, 2), sum(2, 3), sum(3, 4), sum(4, 5)], [3, 4, 1, 3]);
    // Input by destination adds up to the same total, and calls by
    // destination to the same calls.
    let classes = home["classes"].as_array().unwrap().len();
    assert_eq!(sum(5, 5 + classes), 4_400);
    assert_eq!(sum(5 + classes, 5 + 2 * classes), 4);

    let stored: String = fixture
        .index()
        .query_row("SELECT data FROM session_facts", [], |row| row.get(0))
        .unwrap();
    assert!(
        stored
            .chars()
            .all(|c| c.is_ascii_digit() || "{}[]\",:-.calsrowtuepinf".contains(c)),
        "only numbers are stored: {stored}"
    );
}

#[test]
fn story_shows_codex_commands_with_their_own_time_and_exit_code() {
    let fixture = Fixture::new();
    let id = "12345678-9012-3456-7890-123456789012";
    fixture.journal(
        &format!(".codex/sessions/2026/07/20/rollout-demo-{id}.jsonl"),
        &[
            codex("session_meta", json!({"cwd":"/fixtures/beta"})),
            codex("event_msg", json!({"type":"user_message","message":"Count the boats"})),
            codex(
                "response_item",
                json!({"type":"custom_tool_call","name":"exec","call_id":"s1",
                    "input":"await tools.exec_command({cmd: 'git status'})"}),
            ),
            codex_usage(20, 20),
            codex(
                "event_msg",
                json!({"type":"item_completed","started_at_ms":1_000,"completed_at_ms":3_500,"item":{
                    "type":"CommandExecution","id":"x1","command":["zsh","-lc","git status"],
                    "status":"failed","exit_code":2,"aggregated_output":"two boats"}}),
            ),
            codex(
                "response_item",
                json!({"type":"custom_tool_call_output","call_id":"s1",
                    "output":[{"type":"input_text","text":"Script completed"}]}),
            ),
            codex_usage(65, 45),
            codex("event_msg", json!({"type":"agent_message","message":"Two boats."})),
            codex("event_msg", json!({"type":"task_complete"})),
        ],
    );
    let (_server, port, address) = watch(&fixture);
    let story = dashboard_json(port, &address, &format!("/api/story?id=codex%3A{id}"));
    // The log does not name the script that ran a command.
    assert_eq!(story["linked"], false);
    let calls = story["calls"].as_array().unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0]["target"], "git status");
    assert_eq!(calls[0]["took"], 2_500);
    assert_eq!(calls[0]["exit"], 2);
    assert_eq!(calls[0]["failed"], true);
    assert_eq!(calls[0]["request"], 0);
    assert_eq!(story["iterations"][0]["state"], "done");
    assert_eq!(story["iterations"][0]["outcome"], "Two boats.");
}
