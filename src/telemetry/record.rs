use std::env;
use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{self, BufRead, BufReader, IsTerminal, Read, Write};
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use flate2::read::GzDecoder;
use signal_hook::consts::signal::{SIGHUP, SIGINT, SIGTERM};
use signal_hook::iterator::Signals;
use tiny_http::{Header, Method, Request, Response, Server};
use uuid::Uuid;

use super::approval::{self, Observer, Protocol};
use super::otlp::{Signal, decode};
use super::store::Store;
use super::{identifier, native_id, now};
use crate::journal::{Client, providers};

const MAX_BATCH: usize = 8 * 1024 * 1024;
const CHECK_INTERVAL: Duration = Duration::from_millis(120);
const CHILD_POLL_INTERVAL: Duration = Duration::from_millis(25);
const EXPORT_INTERVAL: &str = "1000";

#[derive(Clone, Copy, Default)]
struct ClaudeSignals {
    logs: bool,
    traces: bool,
}

pub fn launch(
    db: &Path,
    custom_db: bool,
    client: Client,
    program: &OsStr,
    args: Vec<OsString>,
    config_dir: &Path,
) -> Result<u8> {
    let upstream = if client == Client::Codex && program == "codex" {
        env::var_os("PATH").and_then(|path| homebrew_codex_after_file_links(&path))
    } else {
        None
    };
    let program = upstream.as_deref().map_or(program, Path::as_os_str);
    let mut signals = match Signals::new([SIGINT, SIGTERM, SIGHUP]) {
        Ok(signals) => signals,
        Err(error) => return launch_unrecorded(client, program, &args, &error.into()),
    };
    let prepared = prepare_recording(db, client, program, &args, config_dir);
    // A terminal interrupt during the version probe or recorder setup
    // happened before the native session existed. Do not start it now.
    if let Some(signal) = signals.pending().next() {
        if let Ok(recording) = prepared {
            recording.stop.store(true, Ordering::Release);
            let _ = recording.store.discard_unstarted_recording(recording.id);
        }
        return Ok(signal_exit_code(signal));
    }
    let PreparedRecording {
        mut command,
        store,
        id,
        capture,
        observer,
        stop,
        receiver,
    } = match prepared {
        Ok(recording) => recording,
        Err(error) => return launch_unrecorded(client, program, &args, &error),
    };

    let source = if capture {
        "local OTLP"
    } else {
        "journal timing"
    };
    let hint = run_hint(db, custom_db, id);
    let start = Instant::now();
    let _ = writeln!(
        io::stderr().lock(),
        "Lens recording #{id} · {} · {source} · {hint}",
        client.name()
    );
    let result = start_child(&mut command, observer, signals, start, || {
        let _ = store.recording_heartbeat(id);
    })
    .with_context(|| format!("run {}", client.name()));
    let (elapsed, ended_at) = result
        .as_ref()
        .map_or_else(|_| (start.elapsed(), now()), |exit| (exit.elapsed, exit.at));
    let elapsed = i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX);
    stop.store(true, Ordering::Release);
    if receiver
        .is_some_and(|status| !matches!(status.recv_timeout(Duration::from_secs(3)), Ok(Ok(()))))
    {
        let _ = store.reject_batch(id);
        let _ = writeln!(
            io::stderr().lock(),
            "Lens recording #{id} · receiver stopped before all data could be checked"
        );
    }
    if result.as_ref().is_ok_and(|exit| !exit.drained) {
        let _ = store.reject_batch(id);
        let _ = writeln!(
            io::stderr().lock(),
            "Lens recording #{id} · some approval events could not be recorded"
        );
    }
    let code = result.as_ref().map_or(1, |exit| exit_code(&exit.status));
    if store
        .finish_recording(id, elapsed, i64::from(code), ended_at)
        .is_err()
    {
        let _ = writeln!(
            io::stderr().lock(),
            "Lens recording #{id} · could not save the final recording status"
        );
    }
    if let Ok(run) = store.recording(id) {
        let source = if run.received() {
            "local OTLP received"
        } else if capture {
            "no local telemetry received"
        } else {
            "journal timing"
        };
        let _ = writeln!(
            io::stderr().lock(),
            "Lens recording #{id} · {source} · {hint}"
        );
    }
    result.map(|_| code)
}

fn launch_unrecorded(
    client: Client,
    program: &OsStr,
    args: &[OsString],
    error: &anyhow::Error,
) -> Result<u8> {
    let _ = writeln!(
        io::stderr().lock(),
        "Lens: recording unavailable ({error:#}); launching {} without recording",
        client.name()
    );
    let error = Command::new(program).args(args).exec();
    Err(error).with_context(|| format!("run {}", client.name()))
}

fn signal_exit_code(signal: i32) -> u8 {
    u8::try_from(128 + signal).unwrap_or(1)
}

struct PreparedRecording {
    command: Command,
    store: Store,
    id: i64,
    capture: bool,
    observer: Option<Observer>,
    stop: Arc<AtomicBool>,
    receiver: Option<mpsc::Receiver<Result<()>>>,
}

fn prepare_recording(
    db: &Path,
    client: Client,
    program: &OsStr,
    args: &[OsString],
    config_dir: &Path,
) -> Result<PreparedRecording> {
    ensure!(
        client != Client::Codex || !overrides_codex_telemetry(args),
        "explicit Codex OTLP settings are preserved"
    );
    let store = Store::open(db).context("open local recording storage")?;
    let version = client_version(program);
    let instructions = match client {
        Client::Codex | Client::Kimi => "AGENTS.md",
        Client::Claude => "CLAUDE.md",
        Client::Qwen => "QWEN.md",
        Client::Antigravity | Client::Gemini => {
            anyhow::bail!("{} supports journal indexing only", client.name())
        }
    };
    let harness = harness_version(&config_dir.join(instructions));
    let cwd = env::current_dir()?;
    let project = if client == Client::Codex {
        option_value(args, "--cd", "-C").map_or(cwd.clone(), |path| cwd.join(path))
    } else {
        cwd
    };
    let kernel = project
        .canonicalize()
        .ok()
        .and_then(|path| kernel_version(&path));
    let mut command = Command::new(program);
    let session = match client {
        Client::Claude => prepare_claude_session(&mut command, args),
        Client::Codex => codex_resume_id(args),
        Client::Qwen | Client::Kimi | Client::Antigravity | Client::Gemini => {
            explicit_session(client, args)
        }
    };
    let claude = if client == Client::Claude {
        local_claude_signals()
    } else {
        ClaudeSignals::default()
    };
    let capture = client == Client::Codex || claude.logs || claude.traces;
    let receiver = if capture {
        let listener =
            TcpListener::bind(("127.0.0.1", 0)).context("open the local telemetry port")?;
        let address = listener.local_addr()?;
        let server = Server::from_listener(listener, None).map_err(anyhow::Error::from_boxed)?;
        let path = format!("/{}/v1/", Uuid::new_v4());
        configure(
            &mut command,
            client,
            &format!("http://{address}{path}"),
            [version.as_deref(), harness.as_deref(), kernel.as_deref()],
            claude,
        );
        Some((server, path, Store::open(db)?))
    } else {
        None
    };
    let protocol = (!io::stdin().is_terminal() && !io::stdout().is_terminal())
        .then(|| approval_protocol(client, args))
        .flatten();
    command.args(args);

    let id = store.start_recording(
        client,
        version.as_deref(),
        harness.as_deref(),
        kernel.as_deref(),
        session.as_deref(),
        capture,
    )?;
    let stop = Arc::new(AtomicBool::new(false));
    let workers = (|| -> Result<_> {
        let observer = protocol
            .map(|protocol| Observer::open(db, id, protocol))
            .transpose()?;
        let receiver = if let Some((server, path, mut collector)) = receiver {
            let worker_stop = Arc::clone(&stop);
            let (done, status) = mpsc::channel();
            thread::Builder::new()
                .name("lens-otlp".into())
                .spawn(move || {
                    let result = receive(&server, &mut collector, client, id, &path, &worker_stop);
                    let _ = done.send(result);
                })
                .context("start the local telemetry receiver")?;
            Some(status)
        } else {
            None
        };
        Ok((observer, receiver))
    })();
    let (observer, receiver) = match workers {
        Ok(workers) => workers,
        Err(error) => {
            let _ = store.discard_unstarted_recording(id);
            return Err(error);
        }
    };
    Ok(PreparedRecording {
        command,
        store,
        id,
        capture,
        observer,
        stop,
        receiver,
    })
}

fn approval_protocol(client: Client, args: &[OsString]) -> Option<Protocol> {
    let flags = args.iter().take_while(|arg| *arg != "--");
    match client {
        Client::Codex => {
            let mut flags = flags.map(OsString::as_os_str).enumerate();
            let index = loop {
                let (index, flag) = flags.next()?;
                if flag == "app-server" {
                    break index;
                }
                if matches!(
                    flag.to_str(),
                    Some("-c" | "--config" | "--enable" | "--disable")
                ) {
                    flags.next()?;
                } else if !flag.to_string_lossy().starts_with('-') {
                    return None;
                }
            };
            let options = &args[index + 1..];
            let other_mode = flags.any(|(_, flag)| {
                matches!(
                    flag.to_str(),
                    Some(
                        "daemon"
                            | "proxy"
                            | "generate-ts"
                            | "generate-json-schema"
                            | "help"
                            | "--help"
                            | "-h"
                            | "--version"
                            | "-V"
                            | "--print-startup-config"
                            | "--startup-sign-out"
                    )
                )
            });
            (!other_mode
                && option_value(options, "--listen", "").is_none_or(|url| url == "stdio://"))
            .then_some(Protocol::Codex)
        }
        Client::Claude
            if flags.clone().any(|arg| arg == "-p" || arg == "--print")
                && option_value(args, "--input-format", "") == Some("stream-json".as_ref())
                && option_value(args, "--output-format", "") == Some("stream-json".as_ref()) =>
        {
            Some(Protocol::Claude)
        }
        Client::Claude | Client::Qwen | Client::Kimi | Client::Antigravity | Client::Gemini => None,
    }
}

fn run_hint(db: &Path, custom_db: bool, id: i64) -> String {
    if !custom_db {
        return format!("lens time --run {id}");
    }
    let location = if db.is_absolute() {
        db.to_path_buf()
    } else {
        env::current_dir().map_or_else(|_| db.to_path_buf(), |cwd| cwd.join(db))
    };
    if let Some(path) = location
        .to_str()
        .filter(|path| !path.chars().any(char::is_control))
    {
        let escaped = path.replace('\'', "'\\''");
        format!("lens --db '{escaped}' time --run {id}")
    } else {
        format!("lens time --run {id} with the same --db option")
    }
}

fn local_claude_signals() -> ClaudeSignals {
    // A managed account can replace a developer's endpoint. Reuse only
    // signals already enabled for an explicitly loopback destination.
    if !env::var("CLAUDE_CODE_ENABLE_TELEMETRY").is_ok_and(|value| value == "1") {
        return ClaudeSignals::default();
    }
    let local = |exporter, endpoint| {
        env::var(exporter).is_ok_and(|value| value == "otlp")
            && env::var(endpoint)
                .or_else(|_| env::var("OTEL_EXPORTER_OTLP_ENDPOINT"))
                .is_ok_and(|value| loopback_endpoint(&value))
    };
    let tracing = [
        "CLAUDE_CODE_ENHANCED_TELEMETRY_BETA",
        "ENABLE_ENHANCED_TELEMETRY_BETA",
    ]
    .iter()
    .any(|key| env::var(key).is_ok_and(|value| value == "1"));
    ClaudeSignals {
        logs: local("OTEL_LOGS_EXPORTER", "OTEL_EXPORTER_OTLP_LOGS_ENDPOINT"),
        traces: tracing && local("OTEL_TRACES_EXPORTER", "OTEL_EXPORTER_OTLP_TRACES_ENDPOINT"),
    }
}

fn loopback_endpoint(value: &str) -> bool {
    let Some(authority) = value
        .strip_prefix("http://")
        .or_else(|| value.strip_prefix("https://"))
    else {
        return false;
    };
    let host = authority.split('/').next().unwrap_or_default();
    matches!(host, "127.0.0.1" | "localhost" | "[::1]")
        || host
            .parse::<std::net::SocketAddr>()
            .is_ok_and(|address| address.ip().is_loopback())
        || host
            .strip_prefix("localhost:")
            .is_some_and(|port| port.parse::<u16>().is_ok())
}

fn configure(
    command: &mut Command,
    client: Client,
    endpoint: &str,
    [version, harness, kernel]: [Option<&str>; 3],
    claude: ClaudeSignals,
) {
    for (key, _) in env::vars_os() {
        if key.to_str().is_some_and(|key| key.starts_with("OTEL_")) {
            command.env_remove(key);
        }
    }
    let attrs = format!(
        "lens.client={},lens.client.version={},lens.harness.version={},lens.kernel.version={}",
        client.id(),
        version.unwrap_or("unknown"),
        harness.unwrap_or("unknown"),
        kernel.unwrap_or("unknown"),
    );
    let uppercase = env::var_os("NO_PROXY");
    let lowercase = env::var_os("no_proxy");
    command
        .env("OTEL_RESOURCE_ATTRIBUTES", attrs)
        .env(
            "NO_PROXY",
            with_loopback(uppercase.clone().or_else(|| lowercase.clone())),
        )
        .env("no_proxy", with_loopback(lowercase.or(uppercase)));
    match client {
        Client::Claude => {
            command
                .env("ENABLE_BETA_TRACING_DETAILED", "0")
                .env_remove("BETA_TRACING_ENDPOINT")
                .env(
                    "OTEL_LOGS_EXPORTER",
                    if claude.logs { "otlp" } else { "none" },
                )
                .env(
                    "OTEL_TRACES_EXPORTER",
                    if claude.traces { "otlp" } else { "none" },
                )
                .env("OTEL_METRICS_EXPORTER", "none")
                .env("OTEL_EXPORTER_OTLP_PROTOCOL", "http/json")
                .env(
                    "OTEL_EXPORTER_OTLP_LOGS_ENDPOINT",
                    format!("{endpoint}logs"),
                )
                .env(
                    "OTEL_EXPORTER_OTLP_TRACES_ENDPOINT",
                    format!("{endpoint}traces"),
                )
                .env("OTEL_LOGS_EXPORT_INTERVAL", EXPORT_INTERVAL)
                .env("OTEL_TRACES_EXPORT_INTERVAL", EXPORT_INTERVAL)
                .env("OTEL_LOG_USER_PROMPTS", "0")
                .env("OTEL_LOG_ASSISTANT_RESPONSES", "0")
                .env("OTEL_LOG_TOOL_DETAILS", "0")
                .env("OTEL_LOG_TOOL_CONTENT", "0")
                .env("OTEL_LOG_RAW_API_BODIES", "0");
        }
        Client::Codex => {
            // Codex currently includes raw tool arguments even with max_bytes=0.
            // The only destination configured here is the in-process filter.
            command.arg("-c").arg(format!(
                "otel={{exporter={{otlp-http={{endpoint=\"{endpoint}logs\",protocol=\"json\"}}}},\
                 metrics_exporter=\"none\",trace_exporter=\"none\",log_user_prompt=false,\
                 log_agent_responses=false,log_guardian_assessments=false,\
                 log_sse_deltas=false,tool_result={{max_bytes=0}}}}"
            ));
        }
        Client::Qwen | Client::Kimi | Client::Antigravity | Client::Gemini => {
            unreachable!("these clients use their local journals")
        }
    }
}

fn with_loopback(existing: Option<OsString>) -> OsString {
    let mut value = existing.unwrap_or_default();
    if value == "*" {
        return value;
    }
    if !value.is_empty() {
        value.push(",");
    }
    value.push("127.0.0.1,localhost");
    value
}

fn overrides_codex_telemetry(args: &[OsString]) -> bool {
    let args = args
        .iter()
        .take_while(|arg| *arg != "--")
        .map(|arg| arg.to_string_lossy());
    let mut config_next = false;
    for arg in args {
        let config = if config_next {
            config_next = false;
            Some(arg.as_ref())
        } else if matches!(arg.as_ref(), "-c" | "--config") {
            config_next = true;
            None
        } else {
            arg.strip_prefix("--config=")
                .or_else(|| arg.strip_prefix("-c="))
                .or_else(|| arg.strip_prefix("-c"))
        };
        if config
            .and_then(|raw| raw.split_once('='))
            .is_some_and(|(key, _)| {
                let top = key.split('.').next().unwrap_or_default().trim();
                top.trim_matches(['\'', '"']) == "otel"
            })
        {
            return true;
        }
    }
    false
}

fn prepare_claude_session(command: &mut Command, args: &[OsString]) -> Option<String> {
    if let Some(id) = option_value(args, "--session-id", "").and_then(OsStr::to_str) {
        return native_id(id);
    }

    let fork = args
        .iter()
        .take_while(|arg| *arg != "--")
        .any(|arg| arg == "--fork-session");
    if let Some(resume) = option_value(args, "--resume", "-r") {
        return (!fork).then(|| native_id(resume.to_str()?)).flatten();
    }
    if !fresh_claude_session(args) {
        return None;
    }
    let id = Uuid::new_v4().hyphenated().to_string();
    command.args(["--session-id", &id]);
    Some(id)
}

fn codex_resume_id(args: &[OsString]) -> Option<String> {
    let id = match args {
        [resume, id, ..] if resume == "resume" => id,
        [exec, resume, id, ..] if (exec == "exec" || exec == "e") && resume == "resume" => id,
        _ => return None,
    };
    native_id(id.to_str()?)
}

fn explicit_session(client: Client, args: &[OsString]) -> Option<String> {
    if args.iter().take_while(|arg| *arg != "--").any(|arg| {
        matches!(
            arg.to_str(),
            Some("--help" | "-h" | "--version" | "-v" | "-V")
        )
    }) {
        return None;
    }
    let id = match client {
        Client::Qwen => {
            if args
                .iter()
                .take_while(|arg| *arg != "--")
                .any(|arg| arg == "--fork-session")
            {
                return None;
            }
            option_value(args, "--session-id", "")
                .or_else(|| option_value(args, "--resume", "-r"))?
                .to_str()
                .filter(|id| providers::is_qwen_id(id))
        }
        Client::Kimi => option_value(args, "--session", "-S")?
            .to_str()
            .filter(|id| providers::is_kimi_id(id)),
        _ => None,
    }?;
    Some(id.to_owned())
}

fn fresh_claude_session(args: &[OsString]) -> bool {
    let excluded = [
        "--resume",
        "--continue",
        "--from-pr",
        "--fork-session",
        "--no-session-persistence",
        "--bg",
        "--help",
        "--version",
        "-c",
        "-r",
        "-h",
        "-v",
    ];
    if args.iter().take_while(|arg| *arg != "--").any(|arg| {
        arg.to_str()
            .is_some_and(|arg| excluded.contains(&arg.split('=').next().unwrap_or(arg)))
    }) {
        return false;
    }
    let subcommands = [
        "agents",
        "attach",
        "auth",
        "auto-mode",
        "doctor",
        "gateway",
        "help",
        "import",
        "install",
        "kill",
        "logs",
        "mcp",
        "plugin",
        "plugins",
        "purge",
        "respawn",
        "rm",
        "setup-token",
        "stop",
        "ultrareview",
        "update",
        "upgrade",
    ];
    !args
        .first()
        .and_then(|arg| arg.to_str())
        .is_some_and(|arg| subcommands.contains(&arg))
}

fn option_value<'a>(args: &'a [OsString], long: &str, short: &str) -> Option<&'a OsStr> {
    let mut args = args.iter().take_while(|arg| *arg != "--");
    while let Some(arg) = args.next() {
        if arg == long || (!short.is_empty() && arg == short) {
            return args.next().map(OsString::as_os_str);
        }
        let Some(arg) = arg.to_str() else {
            continue;
        };
        if let Some(value) = arg
            .strip_prefix(long)
            .and_then(|tail| tail.strip_prefix('='))
        {
            return Some(OsStr::new(value));
        }
        if !short.is_empty()
            && let Some(value) = arg.strip_prefix(short)
        {
            return Some(OsStr::new(value.trim_start_matches('=')));
        }
    }
    None
}

fn homebrew_codex_after_file_links(path: &OsStr) -> Option<PathBuf> {
    let mut codex_paths = env::split_paths(path).filter_map(|directory| {
        let candidate = directory.join("codex");
        let metadata = candidate.metadata().ok()?;
        if !metadata.is_file() || metadata.permissions().mode() & 0o111 == 0 {
            return None;
        }
        candidate.canonicalize().ok()
    });
    let launcher = codex_paths.next()?;
    if !launcher.ends_with("codex-file-links/bin/codex") {
        return None;
    }

    // The iTerm launcher uses an ad-hoc signed build on a TTY. Start the
    // matching Homebrew client with its vendor identity for Keychain access.
    let upstream = codex_paths.find(|path| path != &launcher)?;
    let bin = upstream.parent()?;
    let cask = bin.parent()?.parent()?;
    (bin.ends_with("bin") && cask.ends_with("Caskroom/codex")).then_some(upstream)
}

fn client_version(program: &OsStr) -> Option<String> {
    let output = Command::new(program).arg("--version").output().ok()?;
    let stdout = std::str::from_utf8(&output.stdout).ok()?;
    stdout.split_whitespace().find_map(|word| {
        (word.starts_with(|ch: char| ch.is_ascii_digit()) && word.contains('.'))
            .then(|| identifier(word, 48))
            .flatten()
            .map(str::to_owned)
    })
}

fn harness_version(path: &Path) -> Option<String> {
    let mut lines = BufReader::new(File::open(path).ok()?).lines();
    if lines.next()?.ok()?.trim() != "---" {
        return None;
    }
    for line in lines.take(15).map_while(|line| line.ok()) {
        if line.trim() == "---" {
            break;
        }
        if let Some(value) = line.strip_prefix("version:") {
            let value = value.trim().trim_matches(['"', '\'']);
            return (value.len() <= 48
                && value.split('+').all(|part| identifier(part, 48).is_some()))
            .then(|| value.to_owned());
        }
    }
    None
}

fn kernel_version(cwd: &Path) -> Option<String> {
    for root in cwd.ancestors() {
        if let Ok(file) = File::open(root.join(".vibe/kernel/VERSION")) {
            let mut value = String::new();
            file.take(100).read_to_string(&mut value).ok()?;
            return identifier(value.trim(), 48).map(str::to_owned);
        }
        if root.join(".git").exists() {
            break;
        }
    }
    None
}

struct ChildExit {
    status: ExitStatus,
    elapsed: Duration,
    at: i64,
    drained: bool,
}

fn start_child(
    command: &mut Command,
    observer: Option<Observer>,
    mut signals: Signals,
    started: Instant,
    heartbeat: impl Fn(),
) -> Result<ChildExit> {
    let terminal = File::open("/dev/tty").is_ok();
    if observer.is_some() {
        command.stdin(Stdio::piped()).stdout(Stdio::piped());
    }
    let mut child = command.spawn()?;
    let output = match observer
        .map(|observer| approval::relay(&mut child, observer))
        .transpose()
    {
        Ok(output) => output,
        Err(error) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
    };
    let mut last_heartbeat = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            let at = now();
            let elapsed = started.elapsed();
            let drained = output.is_none_or(approval::Relay::finish);
            return Ok(ChildExit {
                status,
                elapsed,
                at,
                drained,
            });
        }
        for signal in signals.pending() {
            // A terminal sends SIGINT to the foreground group, including the
            // child. macOS can report identical siginfo for a directed SIGINT.
            // SIGTERM remains the directed stop signal for terminal launches.
            if signal != SIGINT || !terminal {
                forward_signal(&child, signal);
            }
        }
        if last_heartbeat.elapsed() >= Duration::from_secs(2) {
            heartbeat();
            last_heartbeat = Instant::now();
        }
        thread::sleep(CHILD_POLL_INTERVAL);
    }
}

fn forward_signal(child: &Child, signal: libc::c_int) {
    // This PID belongs to the unreaped child of this launch.
    unsafe { libc::kill(child.id() as libc::pid_t, signal) };
}

fn exit_code(status: &ExitStatus) -> u8 {
    status
        .code()
        .or_else(|| status.signal().map(|signal| 128 + signal))
        .and_then(|code| u8::try_from(code).ok())
        .unwrap_or(1)
}

fn receive(
    server: &Server,
    index: &mut Store,
    client: Client,
    id: i64,
    path: &str,
    stop: &AtomicBool,
) -> Result<()> {
    let mut stopping = None;
    let logs = format!("{path}{}", Signal::Logs.path());
    let traces = format!("{path}{}", Signal::Traces.path());
    loop {
        if stop.load(Ordering::Acquire) {
            let stopping = stopping.get_or_insert_with(Instant::now);
            if stopping.elapsed() >= Duration::from_millis(450) {
                return Ok(());
            }
        }
        if let Some(mut request) = server.recv_timeout(CHECK_INTERVAL)? {
            let signal = match request.url() {
                url if url == logs => Some(Signal::Logs),
                url if url == traces && client == Client::Claude => Some(Signal::Traces),
                _ => None,
            };
            let code = match signal {
                Some(signal) if request.method() == &Method::Post => {
                    receive_batch(index, client, id, signal, &mut request)
                }
                Some(_) => 405,
                None => 404,
            };
            let _ = request.respond(
                Response::from_string("{}")
                    .with_status_code(code)
                    .with_header(Header::from_bytes("Content-Type", "application/json").unwrap()),
            );
        }
    }
}

fn receive_batch(
    index: &mut Store,
    client: Client,
    id: i64,
    signal: Signal,
    request: &mut Request,
) -> u16 {
    let batch = read_body(request).and_then(|body| decode(&body, client, signal));
    match batch {
        Ok(batch) => match index.save_batch(id, signal, batch) {
            Ok(()) => 200,
            Err(_) => {
                let _ = index.reject_batch(id);
                503
            }
        },
        Err(_) => {
            let _ = index.reject_batch(id);
            400
        }
    }
}

fn read_body(request: &mut Request) -> Result<Vec<u8>> {
    let compressed = request
        .headers()
        .iter()
        .find(|header| header.field.equiv("Content-Encoding"))
        .map(|header| header.value.as_str());
    let compressed = match compressed {
        None | Some("identity") => false,
        Some("gzip") => true,
        _ => anyhow::bail!("unsupported OTLP content encoding"),
    };
    ensure!(
        request.body_length().is_none_or(|len| len <= MAX_BATCH),
        "OTLP batch exceeds the size limit"
    );
    let reader = request.as_reader().take((MAX_BATCH + 1) as u64);
    let mut bytes = Vec::new();
    if compressed {
        GzDecoder::new(reader)
            .take((MAX_BATCH + 1) as u64)
            .read_to_end(&mut bytes)?;
    } else {
        let mut reader = reader;
        reader.read_to_end(&mut bytes)?;
    }
    ensure!(
        bytes.len() <= MAX_BATCH,
        "OTLP batch exceeds the size limit"
    );
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::symlink;

    #[test]
    fn recording_resolves_homebrew_codex_behind_the_file_links_launcher() {
        let temp = tempfile::tempdir().unwrap();
        let launcher = temp.path().join("codex-file-links/bin/codex");
        let homebrew = temp.path().join("Caskroom/codex/0.172.0/bin/codex");
        let other = temp.path().join("custom/bin/codex");
        for executable in [&launcher, &homebrew, &other] {
            fs::create_dir_all(executable.parent().unwrap()).unwrap();
            fs::write(executable, "").unwrap();
            fs::set_permissions(executable, fs::Permissions::from_mode(0o700)).unwrap();
        }
        let brew_bin = temp.path().join("brew/bin");
        fs::create_dir_all(&brew_bin).unwrap();
        symlink(&homebrew, brew_bin.join("codex")).unwrap();

        let launcher_bin = launcher.parent().unwrap();
        let other_bin = other.parent().unwrap();
        let resolve =
            |directories| homebrew_codex_after_file_links(&env::join_paths(directories).unwrap());
        assert_eq!(
            resolve([launcher_bin, launcher_bin, &brew_bin]),
            Some(homebrew.canonicalize().unwrap())
        );
        assert_eq!(resolve([other_bin, launcher_bin, &brew_bin]), None);
        assert_eq!(resolve([launcher_bin, other_bin, &brew_bin]), None);
    }

    #[test]
    fn exact_resume_targets_skip_forks_and_literals() {
        let id = "8447e7ae-7ac8-4407-b131-849ec2f883d3";
        let resolve = |args: &[&str]| {
            let args: Vec<_> = args.iter().map(OsString::from).collect();
            prepare_claude_session(&mut Command::new("claude"), &args)
        };
        assert_eq!(resolve(&["--resume", id]).as_deref(), Some(id));
        assert_eq!(resolve(&["--resume", id, "--fork-session"]), None);
        assert_ne!(resolve(&["--", "--resume", id]).as_deref(), Some(id));
        assert_eq!(resolve(&["--resume"]), None);
        assert_eq!(resolve(&["auth", "status"]), None);
        assert!(resolve(&["--model", "opus", "--effort", "low"]).is_some());
        assert!(resolve(&["-p", "Run a control."]).is_some());
        let codex =
            |args: &[&str]| codex_resume_id(&args.iter().map(OsString::from).collect::<Vec<_>>());
        assert_eq!(codex(&["resume", id]).as_deref(), Some(id));
        assert_eq!(codex(&["exec", "resume", id]).as_deref(), Some(id));
        assert_eq!(codex(&["--", "resume", id]), None);
    }

    #[test]
    fn recognized_claude_endpoints_are_loopback_addresses() {
        assert!(loopback_endpoint("http://127.0.0.1:4318/v1/logs"));
        assert!(loopback_endpoint("http://[::1]:4318"));
        assert!(!loopback_endpoint("http://localhost.example:4318"));
        assert!(!loopback_endpoint(
            "http://localhost:4318@telemetry.example"
        ));
    }

    #[test]
    fn local_routing_preserves_proxy_wildcards_and_rejects_joined_overrides() {
        assert_eq!(with_loopback(Some("*".into())), "*");
        assert_eq!(
            with_loopback(Some(".example".into())),
            ".example,127.0.0.1,localhost"
        );
        assert!(overrides_codex_telemetry(&[
            "-c=otel.exporter='none'".into()
        ]));
        assert!(overrides_codex_telemetry(&[
            "--config=otel.exporter='none'".into()
        ]));
        assert!(!overrides_codex_telemetry(&[
            "-c=model='gpt-6.2-sol'".into()
        ]));
    }
}
