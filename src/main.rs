mod call;
mod detail;
mod evidence;
mod facts;
mod home;
mod index;
mod journal;
mod mask;
mod mcp;
mod messages;
mod overview;
mod review;
mod snapshot;
mod startup;
mod story;
mod subagents;
mod telemetry;
mod titles;
mod tui;
mod update;
mod web;

use std::env;
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::io::{self, BufWriter, ErrorKind, IsTerminal, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use chrono::{DateTime, Local, TimeDelta, Utc};
use clap::{Args, Parser, Subcommand};

use index::{Index, Overview, Session};
use journal::{Client, Discovery};

const WORKFLOW_HELP: &str = "\
Workflows
  Analyze sessions   Run lens watch and open the printed link. Filter the
                     list and open a session. Context links growth to the tools
                     and requests that contributed. Timing shows observed events,
                     waits and checks. lens with no command opens the terminal viewer.
  Find a session     In the terminal viewer, use / to search by name, project
                     or ID. Press p to sort by peak, then Enter for Context.
                     Click a tool result in Details to open its request.
  Explain a rise     In Context, g jumps to the largest comparable rise and p
                     to peak input. Use e for evidence and a for tool actions.
                     Select a compaction to see the before and after counts.
  Check startup      Use s for the first request and b for saved baselines.
                     In Baselines, c marks a comparison reference and v saves
                     the selected session if it is an eligible Codex control.
  Measure a launch   Run lens -- codex, lens -- claude, lens -- qwen or
                     lens -- kimi in the project directory. Add native flags
                     after the client name.
                     Open lens in another tab. Press l for recordings or
                     t for session timing. In Time, j opens the session timeline,
                     o to OTLP and a to approvals when those are available.
  Review the week    Press w in Sessions. Click an example or use Tab and Enter
                     to open its exact request.

  Up/Down move  Tab focus  PgUp/PgDn scroll  Esc back  q quit
  Press r to refresh where shown.

Text command examples
  lens list --since 30d --client codex
  lens show ID --request N
  lens startup list
  lens time --run RUN
  lens review --json
  lens help COMMAND";

#[derive(Parser)]
#[command(
    version,
    about,
    override_usage = "lens [OPTIONS] [COMMAND]\n       lens [--db <PATH>] -- <PROGRAM> [ARG]...",
    after_help = WORKFLOW_HELP
)]
#[command(
    disable_help_flag = true,
    arg(clap::Arg::new("help").long("help").global(true).action(clap::ArgAction::Help).help("Print help"))
)]
struct Cli {
    /// Show diagnostic context on stderr.
    #[arg(short = 'v', long, global = true)]
    verbose: bool,
    /// Override the local SQLite index location.
    #[arg(long, global = true, value_name = "PATH")]
    db: Option<PathBuf>,

    #[command(flatten)]
    list: ListArgs,

    /// Record Codex, Claude Code, Qwen Code or Kimi Code after --.
    #[arg(last = true, value_name = "PROGRAM_AND_ARGS")]
    native: Vec<OsString>,

    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Launch Codex with local recording.
    #[command(hide = true)]
    Codex(AgentArgs),
    /// Launch Claude Code with local recording.
    #[command(hide = true)]
    Claude(AgentArgs),
    /// Serve the local web dashboard and print its link.
    Watch {
        /// Use this local port instead of 7341 or a free one.
        #[arg(long, value_name = "PORT", value_parser = clap::value_parser!(u16).range(1024..))]
        port: Option<u16>,
    },
    /// Print a table of sessions ranked by peak request input.
    List(ListArgs),
    /// Show requests and tool output estimates for one session.
    Show {
        /// The session ID from the list or the full journal ID.
        id: String,
        /// Explain one numbered request and its change from the preceding sample.
        #[arg(long, value_name = "NUMBER", value_parser = clap::value_parser!(u32).range(1..))]
        request: Option<u32>,
    },
    /// Browse, capture and compare startup context baselines.
    Startup {
        #[command(subcommand)]
        command: Option<startup::Command>,
    },
    /// Launch a native coding agent with local recording.
    #[command(hide = true)]
    Record {
        #[arg(value_enum)]
        client: Client,
        /// Arguments passed to the native agent after --.
        #[arg(last = true, value_name = "AGENT_ARG")]
        args: Vec<OsString>,
    },
    /// Inspect timing for a session or list recent Lens recordings.
    Time {
        /// Session ID from Lens or the native journal.
        id: Option<String>,
        /// Inspect a recording even when no session journal is available.
        #[arg(long, conflicts_with = "id", value_name = "RUN", value_parser = clap::value_parser!(i64).range(1..))]
        run: Option<i64>,
    },
    /// Summarize dated evidence for a harness review.
    Review(review::Args),
    /// Serve read-only Lens tools to AI agents over MCP on stdio.
    Mcp,
    /// Print the installed Lens version.
    Version,
    /// Install the latest stable GitHub release in the active Lens home.
    Update {
        /// Install in this root (the executable goes in bin/).
        #[arg(long, value_name = "PATH", conflicts_with = "toolbelt")]
        dir: Option<PathBuf>,
        /// Select the personal Toolbelt home.
        #[arg(long)]
        toolbelt: bool,
        /// Reinstall the release even when its version matches.
        #[arg(long)]
        force: bool,
    },
}

#[derive(Args)]
struct AgentArgs {
    /// Arguments for the native client. Use -- to forward a flag such as --help.
    #[arg(
        trailing_var_arg = true,
        allow_hyphen_values = true,
        value_name = "AGENT_ARG"
    )]
    args: Vec<OsString>,
}

#[derive(Args, Copy, Clone)]
struct ListArgs {
    /// Include sessions active during the last N days (e.g. 30d).
    #[arg(long, value_name = "Nd", conflicts_with = "all", value_parser = parse_days)]
    since: Option<TimeDelta>,

    /// Include all available history.
    #[arg(long)]
    all: bool,

    /// Show only one client.
    #[arg(long, value_enum)]
    client: Option<Client>,

    /// Show only the first N results.
    #[arg(long, value_name = "N", value_parser = clap::value_parser!(u32).range(1..))]
    limit: Option<u32>,
}

impl ListArgs {
    fn overview(&self, index: &Index, most_recent_first: bool) -> Result<Overview> {
        let cutoff = if self.all {
            None
        } else {
            let since = self.since.unwrap_or_else(|| TimeDelta::days(7));
            Some(
                Utc::now()
                    .checked_sub_signed(since)
                    .context("the requested date range is too large")?
                    .timestamp_millis(),
            )
        };
        index.overview(cutoff, self.client, most_recent_first)
    }
}

fn parse_days(value: &str) -> Result<TimeDelta, String> {
    value
        .strip_suffix('d')
        .and_then(|days| days.parse::<i64>().ok())
        .filter(|days| *days > 0)
        .and_then(TimeDelta::try_days)
        .ok_or_else(|| String::from("expected a positive number of days, for example 30d"))
}

fn main() -> std::process::ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(code) => std::process::ExitCode::from(code),
        Err(error)
            if error
                .downcast_ref::<io::Error>()
                .is_some_and(|error| error.kind() == ErrorKind::BrokenPipe) =>
        {
            std::process::ExitCode::SUCCESS
        }
        Err(error) => {
            let _ = writeln!(io::stderr().lock(), "lens: {error:#}");
            std::process::ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<u8> {
    let mut native = cli.native.into_iter();
    let program = native.next();
    ensure!(
        (cli.command.is_none() && program.is_none())
            || !(cli.list.all
                || cli.list.since.is_some()
                || cli.list.client.is_some()
                || cli.list.limit.is_some()),
        "pass filters after 'lens watch' or 'lens list'"
    );
    let command = if let Some(program) = program.as_deref() {
        let Some(client) = Path::new(program)
            .file_name()
            .and_then(OsStr::to_str)
            .and_then(Client::parse_id)
            .filter(|client| client.recordable())
        else {
            let _ = writeln!(io::stderr().lock(), "Lens: native launch without recording");
            let error = std::process::Command::new(program).args(native).exec();
            return Err(error).with_context(|| format!("run native command {program:?}"));
        };
        Some(Command::Record {
            client,
            args: native.collect(),
        })
    } else {
        cli.command.map(|command| match command {
            Command::Codex(AgentArgs { args }) => Command::Record {
                client: Client::Codex,
                args,
            },
            Command::Claude(AgentArgs { args }) => Command::Record {
                client: Client::Claude,
                args,
            },
            other => other,
        })
    };
    match command {
        Some(Command::Version) => {
            writeln!(io::stdout().lock(), "lens {}", env!("CARGO_PKG_VERSION"))?;
            return Ok(0);
        }
        Some(Command::Update {
            force,
            dir,
            toolbelt,
        }) => {
            return update::run(force, dir.as_deref(), toolbelt, cli.verbose).map(|()| 0);
        }
        _ => {}
    }
    let home = env_path("HOME").context("HOME is required to locate the journal directories")?;
    let claude = env_path("CLAUDE_CONFIG_DIR").unwrap_or_else(|| home.join(".claude"));
    let codex = env_path("CODEX_HOME").unwrap_or_else(|| home.join(".codex"));
    let custom_db = cli.db.is_some();
    let db = cli
        .db
        .unwrap_or_else(|| home.join(".toolbelt/lens/index.sqlite3"));
    if cli.verbose {
        eprintln!("Lens index: {}", db.display());
    }
    if let Some(Command::Record { client, args }) = command {
        ensure!(
            client.recordable(),
            "{} supports journal indexing only",
            client.name()
        );
        let config_dir = match client {
            Client::Claude => claude,
            Client::Codex => codex,
            Client::Qwen | Client::Kimi | Client::Antigravity | Client::Gemini => {
                client.config_dir(&home)
            }
        };
        let program = program
            .as_deref()
            .unwrap_or_else(|| OsStr::new(client.id()));
        return telemetry::record::launch(&db, custom_db, client, program, args, &config_dir);
    }
    if let Some(Command::Time { id: None, run }) = command {
        telemetry::show_run(io::stdout().lock(), &db, run)?;
        return Ok(0);
    }
    if let Some(Command::Mcp) = command {
        let sources = web::Sources {
            home,
            claude,
            codex,
        };
        mcp::run(&db, sources, io::stdin().lock(), io::stdout().lock())?;
        return Ok(0);
    }
    if let Some(Command::Watch { port }) = command {
        let sources = web::Sources {
            home,
            claude,
            codex,
        };
        web::run(&db, sources, port, &mut io::stdout().lock())?;
        return Ok(0);
    }
    let interactive = io::stdin().is_terminal()
        && io::stdout().is_terminal()
        && env::var_os("TERM").as_deref() != Some(std::ffi::OsStr::new("dumb"));
    match command {
        None if interactive => {
            tui::run(db, home, claude, codex, cli.list)?;
            return Ok(0);
        }
        _ => {}
    }
    let mut index = Index::open(&db)?;
    if let Some(Command::Startup { command }) = command {
        return startup::run(command, &mut index, &home, &claude, &codex, interactive).map(|()| 0);
    }
    let sources = Discovery::read(&home, &claude, &codex);
    let refresh = index.refresh(&sources)?;
    if sources.roots_found == 0 {
        writeln!(
            io::stderr().lock(),
            "lens: no supported agent journal directories found"
        )?;
    }
    if refresh.unreadable > 0 {
        writeln!(
            io::stderr().lock(),
            "lens: could not read {} journal file(s) or directory entries",
            refresh.unreadable,
        )?;
    }

    let mut out = BufWriter::new(io::stdout().lock());
    match command.unwrap_or(Command::List(cli.list)) {
        Command::List(args) => {
            list(
                &mut out,
                args.overview(&index, false)?,
                args.limit.map(|n| n as usize),
            )?;
        }
        Command::Show { id, request } => {
            ensure!(!id.is_empty(), "a session ID is required");
            let (session, requests, compactions) = index.timeline(&id)?;
            if let Some(number) = request {
                evidence::show(&mut out, &session, &requests, &compactions, number as usize)?;
            } else {
                detail::show(&mut out, &session, &requests, &compactions)?;
            }
        }
        Command::Time { id: Some(id), .. } => {
            telemetry::show_session(&mut out, &index, &home, &id)?;
        }
        Command::Review(args) => {
            review::show(&mut out, &index, &db, &sources, &refresh, args)?;
        }
        Command::Version
        | Command::Codex(_)
        | Command::Claude(_)
        | Command::Watch { .. }
        | Command::Mcp
        | Command::Update { .. }
        | Command::Startup { .. }
        | Command::Record { .. }
        | Command::Time { id: None, .. } => {
            unreachable!("handled before opening the index")
        }
    }
    out.flush()?;
    Ok(0)
}

fn env_path(key: &str) -> Option<PathBuf> {
    env::var_os(key)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

fn list(out: &mut dyn Write, report: Overview, limit: Option<usize>) -> Result<()> {
    if report.sessions.is_empty() {
        writeln!(out, "No sessions with model usage counters in this range.")?;
    } else {
        writeln!(
            out,
            "{:<12}  {:<10}  {:<11}  {:<22}  {:<22}  {:>8}  {:>10}  {:>11}  {:>7}  {:>8}",
            "ID",
            "DATE",
            "CLIENT",
            "PROJECT",
            "MODEL",
            "REQUESTS",
            "SPAN",
            "PEAK INPUT",
            "CACHE",
            "COMPACTS",
        )?;
        let n = limit.unwrap_or(report.sessions.len());
        for session in report.sessions.iter().take(n) {
            writeln!(
                out,
                "{:<12}  {:<10}  {:<11}  {:<22}  {:<22}  {:>8}  {:>10}  {:>11}  {:>7}  {:>8}",
                label(session.short_id(), 12),
                local(session.ended, "%Y-%m-%d"),
                session.client.name(),
                label(session.project(), 22),
                label(session.model.as_deref().unwrap_or("—"), 22),
                grouped(session.requests),
                span(session.started, session.ended),
                number(session.peak),
                cache_share(session),
                grouped(session.compactions),
            )?;
        }
        if n < report.sessions.len() {
            writeln!(out, "\nShowing {n} of {} sessions.", report.sessions.len())?;
        }
    }
    if report.empty > 0 {
        writeln!(
            out,
            "{} journal(s) skipped because they contain no usable model usage counters.",
            report.empty,
        )?;
    }
    if report.bad_records > 0 {
        writeln!(
            out,
            "{} unreadable journal record(s) skipped in this range.",
            report.bad_records
        )?;
    }
    Ok(())
}

fn number(value: Option<i64>) -> String {
    value.map_or_else(|| "—".to_owned(), grouped)
}

fn grouped(value: i64) -> String {
    let digits = value.unsigned_abs().to_string();
    let mut result = String::with_capacity(digits.len() + digits.len() / 3 + 1);
    if value.is_negative() {
        result.push('-');
    }
    for (index, digit) in digits.bytes().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            result.push(',');
        }
        result.push(char::from(digit));
    }
    result
}

fn signed(value: i64) -> String {
    if value.is_negative() {
        grouped(value)
    } else {
        format!("+{}", grouped(value))
    }
}

fn cache_share(session: &Session) -> String {
    if session.input_with_cache_counts > 0 {
        let percent = session.cached as f64 * 100.0 / session.input_with_cache_counts as f64;
        format!("{percent:.0}%")
    } else {
        "—".to_owned()
    }
}

fn local(at: Option<i64>, pattern: &str) -> String {
    at.and_then(DateTime::<Utc>::from_timestamp_millis)
        .map_or_else(
            || "—".to_owned(),
            |value| value.with_timezone(&Local).format(pattern).to_string(),
        )
}

fn span(start: Option<i64>, end: Option<i64>) -> impl fmt::Display {
    let elapsed = start
        .zip(end)
        .map(|(start, end)| (end - start).div_euclid(1000));
    match elapsed {
        Some(seconds) if seconds < 60 => format!("{seconds}s"),
        Some(seconds) if seconds < 3600 => format!("{}m {}s", seconds / 60, seconds % 60),
        Some(seconds) if seconds < 86_400 => format!("{}h {}m", seconds / 3600, seconds / 60 % 60),
        Some(seconds) => format!("{}d {}h", seconds / 86_400, seconds / 3600 % 24),
        None => "—".to_owned(),
    }
}

fn label(value: &str, width: usize) -> String {
    let mut characters = value.chars().map(|character| {
        if character.is_control() {
            '�'
        } else {
            character
        }
    });
    let mut label = characters.by_ref().take(width).collect::<String>();
    if characters.next().is_some() {
        label.pop();
        label.push('…');
    }
    label
}
