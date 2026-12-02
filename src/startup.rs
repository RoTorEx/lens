mod claude;
mod codex;

use std::collections::BTreeMap;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use clap::Subcommand;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::index::{Index, Request, Session};
use crate::journal::{Client, Discovery};
use crate::{grouped, label, local, number, signed};

#[derive(Subcommand)]
pub enum Command {
    /// Save a startup baseline for a client.
    Capture {
        #[arg(value_enum)]
        client: Client,
        /// Codex session ID from a fresh control session.
        #[arg(long)]
        session: Option<String>,
        /// Claude model to use for the control session.
        #[arg(long)]
        model: Option<String>,
        /// Existing workspace for a Claude control session.
        #[arg(long)]
        workspace: Option<PathBuf>,
        /// Label the harness version when unavailable in the source.
        #[arg(long)]
        harness_version: Option<String>,
        /// Record the kernel version used by the measured project.
        #[arg(long)]
        kernel_version: Option<String>,
    },
    /// List saved baselines as text.
    List,
    /// Show a saved baseline and its sources.
    Show { id: i64 },
    /// Compare two baselines from the same recorded setup.
    Compare { before: i64, after: i64 },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Method {
    ClaudeContext,
    CodexJournal,
}

impl Method {
    pub fn name(self) -> &'static str {
        match self {
            Self::ClaudeContext => "Claude Code context estimates",
            Self::CodexJournal => "Codex journal · o200k estimates",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Source {
    pub name: String,
    pub tokens: Option<i64>,
    pub reason: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Category {
    pub name: String,
    pub tokens: i64,
    pub deferred: bool,
    pub sources: Vec<Source>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Snapshot {
    pub client: Client,
    pub model: String,
    pub client_version: Option<String>,
    pub harness_version: Option<String>,
    pub kernel_version: Option<String>,
    pub workspace: String,
    pub launch: String,
    pub effort: Option<String>,
    pub measured_at: Option<i64>,
    pub session: Option<String>,
    pub reported: i64,
    pub capacity: Option<i64>,
    pub method: Method,
    pub categories: Vec<Category>,
    #[serde(default)]
    pub control: bool,
    #[serde(default)]
    launch_fingerprint: Option<String>,
}

impl Snapshot {
    pub fn estimated(&self) -> i64 {
        self.categories
            .iter()
            .filter(|category| !category.deferred)
            .map(|category| category.tokens)
            .sum()
    }

    pub fn remainder(&self) -> i64 {
        self.reported - self.estimated()
    }

    pub fn estimate_summary(&self) -> String {
        let estimate = self.estimated();
        let share = if self.reported > 0 {
            let percent = 100.0 * estimate as f64 / self.reported as f64;
            if estimate > self.reported {
                format!("{percent:.1}% · estimate exceeds reported input")
            } else {
                format!("{percent:.1}%")
            }
        } else {
            "share unavailable".into()
        };
        format!(
            "~{} / {} input ({share})",
            grouped(estimate),
            grouped(self.reported)
        )
    }

    pub fn status(&self) -> &'static str {
        match (self.control, self.launch_fingerprint.is_some()) {
            (true, true) => "Verified hi control",
            (true, false) => "Verified hi · setup incomplete",
            (false, _) => "Control prompt unverified",
        }
    }

    fn same_setup(&self, other: &Self) -> bool {
        self.launch_fingerprint
            .as_ref()
            .is_some_and(|key| other.launch_fingerprint.as_ref() == Some(key))
            && self.client == other.client
            && self.model == other.model
            && self.client_version == other.client_version
            && self.workspace == other.workspace
            && self.effort == other.effort
            && self.capacity == other.capacity
            && self.method == other.method
    }

    pub fn compare<'a>(&'a self, after: &'a Self) -> Result<Vec<Delta<'a>>> {
        ensure!(
            self.control && after.control,
            "comparison requires two verified hi controls; capture a fresh baseline"
        );
        ensure!(
            self.launch_fingerprint.is_some() && after.launch_fingerprint.is_some(),
            "comparison requires recorded launch settings for both controls; capture fresh baselines"
        );
        ensure!(
            self.same_setup(after),
            "choose baselines with the same client, model, client version, workspace and launch settings"
        );
        let mut rows = BTreeMap::<_, [Option<i64>; 2]>::new();
        for (side, snapshot) in [self, after].into_iter().enumerate() {
            for category in snapshot.categories.iter().filter(|row| !row.deferred) {
                let counts = rows.entry(category.name.as_str()).or_default();
                *counts[side].get_or_insert(0) += category.tokens;
            }
        }
        Ok(rows
            .into_iter()
            .map(|(name, [before, after])| Delta {
                name,
                before,
                after,
            })
            .collect())
    }
}

fn launch_fingerprint(mut settings: Value) -> String {
    settings.sort_all_objects();
    format!("{:x}", Sha256::digest(settings.to_string()))
}

pub struct Delta<'a> {
    pub name: &'a str,
    pub before: Option<i64>,
    pub after: Option<i64>,
}

pub fn comparison_values(before: Option<i64>, after: Option<i64>) -> String {
    let count = |value: Option<i64>| value.map_or_else(|| "No data".into(), grouped);
    let change = before
        .zip(after)
        .map_or_else(|| "—".into(), |(before, after)| signed(after - before));
    format!("{:>8}  →  {:>8}   {change}", count(before), count(after))
}

pub struct SessionSample {
    pub snapshot: Snapshot,
    pub cold_start: bool,
}

#[derive(Clone)]
pub struct Baseline {
    pub id: i64,
    pub snapshot: Snapshot,
}

pub enum BaselineLink {
    Matched(Box<Baseline>),
    Missing,
    UnknownSetup,
    UnknownStart,
}

pub fn baseline_link(sample: Option<&SessionSample>, baselines: &[Baseline]) -> BaselineLink {
    let Some(sample) = sample else {
        return BaselineLink::UnknownSetup;
    };
    if !sample.cold_start {
        return BaselineLink::UnknownStart;
    }
    let sample = &sample.snapshot;
    if sample.launch_fingerprint.is_none() || sample.harness_version.is_none() {
        return BaselineLink::UnknownSetup;
    }
    baselines
        .iter()
        .find(|baseline| {
            let candidate = &baseline.snapshot;
            candidate.control
                && sample.same_setup(candidate)
                && sample.harness_version == candidate.harness_version
                && sample.kernel_version == candidate.kernel_version
        })
        .map_or(BaselineLink::Missing, |baseline| {
            BaselineLink::Matched(Box::new(baseline.clone()))
        })
}

pub fn from_session(
    session: &Session,
    first: &Request,
    instructions: Option<&str>,
) -> Result<Option<SessionSample>> {
    match session.client {
        Client::Codex => codex::from_journal(session, first, instructions),
        Client::Claude | Client::Qwen | Client::Kimi | Client::Antigravity | Client::Gemini => {
            Ok(None)
        }
    }
}

pub fn core_instructions(directory: &Path, client: Client) -> Option<String> {
    let name = match client {
        Client::Claude => "CLAUDE.md",
        Client::Codex => "AGENTS.md",
        Client::Qwen | Client::Kimi | Client::Antigravity | Client::Gemini => return None,
    };
    std::fs::read_to_string(directory.join(name)).ok()
}

fn instruction_version(text: &str) -> Option<String> {
    let mut lines = text.trim_start().lines();
    (lines.next()? == "---").then_some(())?;
    lines
        .take_while(|line| line.trim() != "---")
        .find_map(|line| {
            let version = line
                .strip_prefix("version:")?
                .trim()
                .trim_matches(['\'', '"']);
            (!version.is_empty()
                && version.len() <= 80
                && version
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || ".-_+".contains(ch)))
            .then(|| version.to_owned())
        })
}

fn metadata(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(|v| label(v, 160))
}

pub fn run(
    command: Option<Command>,
    index: &mut Index,
    home: &Path,
    claude_root: &Path,
    codex_root: &Path,
    interactive: bool,
) -> Result<()> {
    if command.is_none() && interactive {
        let (baselines, unreadable) = index.read_baselines()?;
        return crate::tui::startup::run(baselines, unreadable);
    }
    let mut out = BufWriter::new(std::io::stdout().lock());
    match command.unwrap_or(Command::List) {
        Command::Capture {
            client,
            session,
            model,
            workspace,
            harness_version,
            kernel_version,
        } => {
            let mut snapshot = match client {
                Client::Claude => {
                    ensure!(
                        session.is_none(),
                        "Claude capture starts its own control session"
                    );
                    claude::capture(claude_root, model.as_deref(), workspace.as_deref())?
                }
                Client::Codex => {
                    ensure!(model.is_none(), "the Codex model comes from its journal");
                    ensure!(
                        workspace.is_none(),
                        "the Codex workspace comes from its journal"
                    );
                    let id = session
                        .as_deref()
                        .context("pass --session with a Codex session ID")?;
                    index.refresh(&Discovery::read(home, claude_root, codex_root))?;
                    codex_control(index, id, codex_root)?
                }
                Client::Qwen | Client::Kimi | Client::Antigravity | Client::Gemini => {
                    anyhow::bail!("startup baseline capture is available for Codex and Claude Code")
                }
            };
            if let Some(version) = metadata(harness_version.as_deref()) {
                snapshot.harness_version = Some(version);
            }
            if let Some(version) = metadata(kernel_version.as_deref()) {
                snapshot.kernel_version = Some(version);
            }
            let id = index.save_baseline(&snapshot)?;
            writeln!(out, "Saved baseline #{id}")?;
            write_snapshot(&mut out, &snapshot)?;
        }
        Command::List => {
            let baselines = readable_baselines(index)?;
            if baselines.is_empty() {
                writeln!(
                    out,
                    "No startup baselines. Use lens startup capture --help."
                )?;
            }
            for baseline in baselines {
                let snapshot = &baseline.snapshot;
                writeln!(
                    out,
                    "#{}  {}  {}  harness {}  {}  ·  {}",
                    baseline.id,
                    snapshot.client.name(),
                    snapshot.model,
                    snapshot.harness_version.as_deref().unwrap_or("unknown"),
                    local(snapshot.measured_at, "%Y-%m-%d %H:%M"),
                    snapshot.status(),
                )?;
            }
        }
        Command::Show { id } => {
            let baselines = readable_baselines(index)?;
            write_snapshot(&mut out, &baseline(&baselines, id)?.snapshot)?;
        }
        Command::Compare { before, after } => {
            let baselines = readable_baselines(index)?;
            let before = &baseline(&baselines, before)?.snapshot;
            let after = &baseline(&baselines, after)?.snapshot;
            let delta = before.compare(after)?;
            writeln!(
                out,
                "First input (reported)  {}",
                signed(after.reported - before.reported)
            )?;
            writeln!(
                out,
                "Unattributed difference  {}",
                signed(after.remainder() - before.remainder())
            )?;
            for row in delta {
                writeln!(
                    out,
                    "{:<25} {}",
                    row.name,
                    comparison_values(row.before, row.after)
                )?;
            }
        }
    }
    Ok(out.flush()?)
}

fn readable_baselines(index: &Index) -> Result<Vec<Baseline>> {
    let (baselines, unreadable) = index.read_baselines()?;
    if unreadable > 0 {
        let _ = writeln!(
            std::io::stderr().lock(),
            "lens: {unreadable} unreadable saved baselines"
        );
    }
    Ok(baselines)
}

pub(crate) fn codex_control(index: &Index, id: &str, codex_root: &Path) -> Result<Snapshot> {
    let (session, requests, _) = index.timeline(id)?;
    ensure!(session.client == Client::Codex, "select a Codex session");
    let first = requests
        .first()
        .context("the session has no request counters")?;
    let instructions = core_instructions(codex_root, Client::Codex);
    let snapshot = from_session(&session, first, instructions.as_deref())?
        .context("the journal has no visible startup blocks")?
        .snapshot;
    ensure!(
        snapshot.control,
        "choose a fresh Codex session with a single plain hi as its first prompt"
    );
    Ok(snapshot)
}

fn baseline(baselines: &[Baseline], id: i64) -> Result<&Baseline> {
    baselines
        .iter()
        .find(|baseline| baseline.id == id)
        .with_context(|| format!("no startup baseline #{id}"))
}

fn write_snapshot(out: &mut dyn Write, snapshot: &Snapshot) -> Result<()> {
    writeln!(out, "{} · {}", snapshot.client.name(), snapshot.model)?;
    writeln!(out, "Measurement  {}", snapshot.status())?;
    writeln!(
        out,
        "Harness  {}",
        snapshot.harness_version.as_deref().unwrap_or("Unknown")
    )?;
    if let Some(kernel) = &snapshot.kernel_version {
        writeln!(out, "Kernel   {kernel}")?;
    }
    writeln!(
        out,
        "Workspace  {} · {}",
        snapshot.workspace, snapshot.launch
    )?;
    writeln!(
        out,
        "Measured  {}",
        local(snapshot.measured_at, "%Y-%m-%d %H:%M:%S")
    )?;
    if let Some(session) = &snapshot.session {
        writeln!(out, "Session  {session}")?;
    }
    writeln!(
        out,
        "First input (reported)  {} tokens",
        grouped(snapshot.reported)
    )?;
    if let Some(capacity) = snapshot.capacity {
        writeln!(out, "Context window  {} tokens", grouped(capacity))?;
    }
    writeln!(
        out,
        "{}  {}",
        snapshot.method.name(),
        snapshot.estimate_summary()
    )?;
    writeln!(
        out,
        "Unattributed difference  {}",
        signed(snapshot.remainder())
    )?;
    for category in &snapshot.categories {
        let phase = if category.deferred {
            " · on demand"
        } else {
            ""
        };
        writeln!(
            out,
            "\n{}  ~{}{phase}",
            category.name,
            grouped(category.tokens)
        )?;
        for source in &category.sources {
            let reason = source.reason.as_deref().unwrap_or("");
            writeln!(
                out,
                "  {:>8}  {}  {reason}",
                number(source.tokens),
                source.name
            )?;
        }
    }
    Ok(())
}
