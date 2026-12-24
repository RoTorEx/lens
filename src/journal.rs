pub(crate) mod antigravity;
pub(crate) mod gemini;
pub(crate) mod providers;

use std::borrow::Cow;
use std::collections::HashMap;
use std::fs::{self, File, Metadata};
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use chrono::DateTime;
use memchr::memmem;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use serde_json::value::RawValue;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Client {
    Claude,
    Codex,
    Qwen,
    Kimi,
    Antigravity,
    Gemini,
}

impl Client {
    pub fn id(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Qwen => "qwen",
            Self::Kimi => "kimi",
            Self::Antigravity => "antigravity",
            Self::Gemini => "gemini",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Claude => "Claude Code",
            Self::Codex => "Codex",
            Self::Qwen => "Qwen Code",
            Self::Kimi => "Kimi Code",
            Self::Antigravity => "Antigravity CLI",
            Self::Gemini => "Gemini CLI",
        }
    }

    pub fn from_id(id: &str) -> Self {
        Self::parse_id(id).expect("invalid client in the Lens index")
    }

    pub fn parse_id(id: &str) -> Option<Self> {
        match id {
            "claude" => Some(Self::Claude),
            "codex" => Some(Self::Codex),
            "qwen" => Some(Self::Qwen),
            "kimi" => Some(Self::Kimi),
            "antigravity" => Some(Self::Antigravity),
            "gemini" => Some(Self::Gemini),
            _ => None,
        }
    }

    pub fn config_dir(self, home: &Path) -> PathBuf {
        let (variable, default) = match self {
            Self::Claude => ("CLAUDE_CONFIG_DIR", ".claude"),
            Self::Codex => ("CODEX_HOME", ".codex"),
            Self::Qwen => ("QWEN_HOME", ".qwen"),
            Self::Kimi => ("KIMI_CODE_HOME", ".kimi-code"),
            Self::Antigravity => return home.join(".gemini/antigravity-cli"),
            // GEMINI_CLI_HOME replaces the home directory, not the .gemini directory.
            Self::Gemini => {
                return configured_path("GEMINI_CLI_HOME", home)
                    .unwrap_or_else(|| home.to_owned())
                    .join(".gemini");
            }
        };
        configured_path(variable, home).unwrap_or_else(|| home.join(default))
    }

    /// The revision of what Lens reads from this client's journals. Raising it
    /// reindexes them once, even when the files have not changed.
    pub fn reader(self) -> i64 {
        match self {
            // 1: checkpoints became compaction markers.
            Self::Antigravity => 1,
            _ => 0,
        }
    }

    pub fn recordable(self) -> bool {
        matches!(self, Self::Claude | Self::Codex | Self::Qwen | Self::Kimi)
    }
}

fn configured_path(variable: &str, home: &Path) -> Option<PathBuf> {
    let path = std::env::var_os(variable).filter(|value| !value.is_empty())?;
    let path = PathBuf::from(path);
    Some(match path.strip_prefix("~") {
        Ok(relative) => home.join(relative),
        Err(_) => path,
    })
}

#[derive(Debug)]
pub struct Journal {
    pub client: Client,
    pub path: PathBuf,
    pub key: String,
    pub stamp: FileStamp,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FileStamp {
    pub dev: i64,
    pub ino: i64,
    pub size: i64,
    pub mtime: i64,
    pub mtime_ns: i64,
    pub changed_at_ns: i64,
}

impl FileStamp {
    pub fn from_meta(meta: &Metadata) -> Self {
        Self {
            dev: meta.dev() as i64,
            ino: meta.ino() as i64,
            size: meta.len() as i64,
            mtime: meta.mtime(),
            mtime_ns: meta.mtime_nsec(),
            changed_at_ns: meta
                .ctime()
                .saturating_mul(1_000_000_000)
                .saturating_add(meta.ctime_nsec()),
        }
    }

    pub fn same_file(self, other: Self) -> bool {
        self.dev == other.dev && self.ino == other.ino
    }
}

pub struct Discovery {
    pub journals: Vec<Journal>,
    pub roots_found: usize,
    pub unreadable: usize,
}

// A profile can share the native journal directory. Walk that stable path
// directly so retargeting the link cannot redirect an indexed journal.
fn profile_root(profile: &Path, native: &Path, name: &str) -> PathBuf {
    let root = profile.join(name);
    if profile != native && fs::read_link(&root).is_ok_and(|link| link == native.join(name)) {
        return native.join(name);
    }
    root
}

impl Discovery {
    pub fn read(home: &Path, claude: &Path, codex: &Path) -> Self {
        let qwen = Client::Qwen.config_dir(home);
        let qwen = configured_path("QWEN_RUNTIME_DIR", home)
            .or_else(|| providers::qwen_runtime_dir(&qwen, home))
            .unwrap_or(qwen);
        let gemini = Client::Gemini.config_dir(home);
        let native_claude = home.join(".claude");
        let native_codex = home.join(".codex");
        let roots = [
            (
                Client::Claude,
                profile_root(claude, &native_claude, "projects"),
            ),
            (
                Client::Codex,
                profile_root(codex, &native_codex, "sessions"),
            ),
            (
                Client::Codex,
                profile_root(codex, &native_codex, "archived_sessions"),
            ),
            (Client::Qwen, qwen.join("projects")),
            (Client::Kimi, Client::Kimi.config_dir(home).join("sessions")),
            (
                Client::Antigravity,
                Client::Antigravity.config_dir(home).join("brain"),
            ),
            (Client::Gemini, gemini.join("tmp")),
            // The native macOS sandbox-exec runtime keeps journals in the cache.
            (
                Client::Gemini,
                gemini.with_file_name(".cache").join(".gemini/tmp"),
            ),
        ];
        let mut discovery = Self {
            journals: Vec::new(),
            roots_found: 0,
            unreadable: 0,
        };
        let mut journals = HashMap::new();
        for (client, root) in roots {
            match fs::symlink_metadata(&root) {
                Ok(meta) if meta.is_dir() => {
                    discovery.roots_found += 1;
                    discovery.walk(client, &root, 0, &mut journals);
                }
                Ok(_) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => discovery.unreadable += 1,
            }
        }
        discovery.journals = journals.into_values().collect();
        discovery
            .journals
            .sort_unstable_by(|a, b| a.path.cmp(&b.path));
        discovery
    }

    fn walk(
        &mut self,
        client: Client,
        root: &Path,
        depth: usize,
        journals: &mut HashMap<String, Journal>,
    ) {
        let entries = match fs::read_dir(root) {
            Ok(entries) => entries,
            Err(_) => {
                self.unreadable += 1;
                return;
            }
        };
        for entry in entries {
            let Ok(entry) = entry else {
                self.unreadable += 1;
                continue;
            };
            let Ok(kind) = entry.file_type() else {
                self.unreadable += 1;
                continue;
            };
            let path = entry.path();
            if kind.is_dir() {
                // Child journals have their own counters and may replay a parent transcript.
                let name = entry.file_name();
                let descend = match client {
                    Client::Claude => name != "subagents",
                    Client::Codex => true,
                    Client::Qwen | Client::Gemini => depth == 0 || depth == 1 && name == "chats",
                    Client::Kimi => {
                        depth < 2 || depth == 2 && name == "agents" || depth == 3 && name == "main"
                    }
                    Client::Antigravity => match depth {
                        0 => name.to_str().is_some_and(is_uuid),
                        1 => name == ".system_generated",
                        2 => name == "logs",
                        _ => false,
                    },
                };
                if descend {
                    self.walk(client, &path, depth + 1, journals);
                }
                continue;
            }
            if !kind.is_file()
                || !path
                    .extension()
                    .is_some_and(|ext| ext == "jsonl" || client == Client::Gemini && ext == "json")
            {
                continue;
            }
            if path.to_str().is_none() {
                self.unreadable += 1;
                continue;
            }
            let Some(name) = path.file_stem().and_then(|stem| stem.to_str()) else {
                self.unreadable += 1;
                continue;
            };
            if (client == Client::Codex && !name.starts_with("rollout-"))
                || (client == Client::Claude && name.starts_with("agent-"))
            {
                continue;
            }
            let gemini_id;
            let native_id = match client {
                Client::Gemini => {
                    if depth != 2 || !name.starts_with("session-") {
                        continue;
                    }
                    match gemini::session_id(&path) {
                        Ok(Some(id)) => gemini_id = id,
                        Ok(None) => continue,
                        Err(_) => {
                            self.unreadable += 1;
                            continue;
                        }
                    }
                    gemini_id.as_str()
                }
                Client::Antigravity => {
                    if depth != 3 || name != "transcript_full" {
                        continue;
                    }
                    let Some(id) = path
                        .ancestors()
                        .nth(3)
                        .and_then(Path::file_name)
                        .and_then(|v| v.to_str())
                    else {
                        continue;
                    };
                    id
                }
                Client::Qwen if depth != 2 => continue,
                Client::Kimi => {
                    if depth != 4 || name != "wire" {
                        continue;
                    }
                    let Some(id) = providers::kimi_session_id(&path) else {
                        continue;
                    };
                    id
                }
                _ => name
                    .get(name.len().saturating_sub(36)..)
                    .filter(|id| is_uuid(id))
                    .unwrap_or(name),
            };
            let key = format!("{}:{native_id}", client.id());
            // The active root is read first. A duplicate archive is a second copy of that session.
            // Gemini resumes a legacy .json document in a sibling .jsonl journal.
            if let Some(existing) = journals.get(&key)
                && !(client == Client::Gemini
                    && existing.path.extension().is_some_and(|ext| ext == "json")
                    && path.extension().is_some_and(|ext| ext == "jsonl"))
            {
                continue;
            }
            match entry.metadata() {
                Ok(meta) => {
                    journals.insert(
                        key.clone(),
                        Journal {
                            client,
                            path,
                            key,
                            stamp: FileStamp::from_meta(&meta),
                        },
                    );
                }
                Err(_) => self.unreadable += 1,
            }
        }
    }
}

fn is_uuid(value: &str) -> bool {
    value.len() == 36
        && value.bytes().enumerate().all(|(i, byte)| match i {
            8 | 13 | 18 | 23 => byte == b'-',
            _ => byte.is_ascii_hexdigit(),
        })
}

pub(crate) fn events(
    journal: &Journal,
    mut visit: impl FnMut(i64, Option<i64>, IndexEvent<'_>) -> Result<()>,
) -> Result<(i64, i64)> {
    if journal.client == Client::Gemini {
        return gemini::scan(&journal.path, journal.stamp, &journal.key, visit);
    }
    let mut bad = 0;
    let offset = scan(
        &journal.path,
        journal.stamp,
        0,
        journal.stamp.size,
        |offset, bytes| {
            match indexing(journal.client, bytes, offset) {
                Ok(Some((at, event))) => visit(offset, at, event)?,
                Ok(None) => {}
                Err(_) => bad += 1,
            }
            Ok(())
        },
    )?;
    Ok((offset, bad))
}

pub fn indexing(
    client: Client,
    line: &[u8],
    offset: i64,
) -> serde_json::Result<Option<(Option<i64>, IndexEvent<'_>)>> {
    if client == Client::Antigravity {
        return antigravity::indexing(line).map(Some);
    }
    if matches!(client, Client::Qwen | Client::Kimi) {
        return providers::indexing(client, line, offset).map(Some);
    }
    let frame = Frame::read(line)?;
    if frame.sidechain {
        return Ok(None);
    }
    frame
        .indexing(client, offset)
        .map(|event| Some((frame.time(), event)))
}

pub fn scan(
    path: &Path,
    stamp: FileStamp,
    start: i64,
    end: i64,
    mut visit: impl FnMut(i64, &[u8]) -> Result<()>,
) -> Result<i64> {
    let file = File::open(path).context("open journal")?;
    let opened = FileStamp::from_meta(&file.metadata()?);
    let changed = || {
        io::Error::new(
            io::ErrorKind::Interrupted,
            "journal changed during the read",
        )
    };
    if opened.size < end || opened != stamp {
        return Err(changed().into());
    }
    let mut input = BufReader::with_capacity(128 * 1024, file);
    input.seek(SeekFrom::Start(start as u64))?;
    let mut input = input.take((end - start) as u64);
    let mut position = start;
    let mut line = Vec::with_capacity(16 * 1024);
    loop {
        line.clear();
        let count = input.read_until(b'\n', &mut line)?;
        if count == 0 || !line.ends_with(b"\n") {
            break;
        }
        if !line.iter().all(u8::is_ascii_whitespace) {
            visit(position, &line)?;
        }
        position += count as i64;
    }
    if FileStamp::from_meta(&input.get_ref().get_ref().metadata()?) != opened {
        return Err(changed().into());
    }
    Ok(position)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_rejects_a_journal_changed_inside_the_read() {
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), "first\nsecond\n").unwrap();
        let stamp = FileStamp::from_meta(&file.as_file().metadata().unwrap());
        let error = scan(file.path(), stamp, 0, stamp.size, |offset, _| {
            if offset == 0 {
                std::fs::write(file.path(), "rewritten\nsecond\nthird\n")?;
            }
            Ok(())
        })
        .unwrap_err();
        assert_eq!(
            error.downcast_ref::<io::Error>().unwrap().kind(),
            io::ErrorKind::Interrupted
        );
        assert!(scan(file.path(), stamp, 0, stamp.size, |_, _| Ok(())).is_err());
    }
}

#[derive(Deserialize)]
pub struct Frame<'a> {
    #[serde(rename = "type", default)]
    pub kind: &'a str,
    pub subtype: Option<&'a str>,
    pub timestamp: Option<&'a str>,
    #[serde(borrow)]
    pub cwd: Option<Cow<'a, str>>,
    #[serde(rename = "requestId")]
    pub request_id: Option<&'a str>,
    pub uuid: Option<&'a str>,
    #[serde(rename = "isSidechain", default)]
    pub sidechain: bool,
    #[serde(borrow)]
    pub payload: Option<&'a RawValue>,
    #[serde(borrow)]
    pub message: Option<&'a RawValue>,
}

impl<'a> Frame<'a> {
    pub fn read(bytes: &'a [u8]) -> serde_json::Result<Self> {
        serde_json::from_slice(bytes)
    }

    pub fn time(&self) -> Option<i64> {
        DateTime::parse_from_rfc3339(self.timestamp?)
            .ok()
            .map(|ts| ts.timestamp_millis())
    }

    pub fn claude_sample(&self, message_id: Option<&str>, offset: i64) -> String {
        match (self.request_id, message_id.or(self.uuid)) {
            (Some(request), Some(message)) => format!("{request}/{message}"),
            (Some(id), None) | (None, Some(id)) => id.to_owned(),
            _ => format!("offset:{offset}"),
        }
    }

    pub(crate) fn indexing(
        &self,
        client: Client,
        offset: i64,
    ) -> serde_json::Result<IndexEvent<'a>> {
        let mut event = IndexEvent {
            cwd: self.cwd.clone(),
            ..IndexEvent::default()
        };
        match (client, self.kind, self.subtype) {
            (Client::Claude, "assistant", _) => {
                if let Some(message) = self.message {
                    let claude: ClaudeMessage<'_> = serde_json::from_str(message.get())?;
                    if claude.model != Some("<synthetic>") {
                        event.model = claude.model;
                        event.request = claude.usage.and_then(Usage::claude).map(|usage| {
                            let key = self.claude_sample(claude.id, offset);
                            (key, usage)
                        });
                    }
                }
            }
            (Client::Claude, "system", Some("compact_boundary")) => {
                event.compaction = Some("compact_boundary");
            }
            (Client::Codex, "compacted", _) => {
                event.compaction = Some("compacted");
            }
            (Client::Codex, "session_meta" | "turn_context", _) => {
                if let Some(payload) = self.payload {
                    let codex: CodexIndex<'_> = serde_json::from_str(payload.get())?;
                    event.cwd = codex.cwd;
                    event.model = codex.model;
                }
            }
            (Client::Codex, "event_msg", _) => {
                if let Some(payload) = self.payload.filter(|payload| {
                    let bytes = payload.get().as_bytes();
                    memmem::find(bytes, b"\"token_count\"").is_some()
                        || memmem::find(bytes, b"\"context_compacted\"").is_some()
                }) {
                    let codex: CodexIndex<'_> = serde_json::from_str(payload.get())?;
                    match codex.kind {
                        "token_count" => {
                            if let Some(info) = codex.info {
                                event.request =
                                    info.last_token_usage.and_then(Usage::codex).map(|usage| {
                                        let key = info.total_token_usage.and_then(|total| {
                                            Some(format!(
                                                "{}/{}/{}/{}/{}/{}",
                                                total.input_tokens?,
                                                total.output_tokens?,
                                                total.cached_input_tokens.unwrap_or_default(),
                                                total.cache_write_input_tokens.unwrap_or_default(),
                                                total.reasoning_output_tokens.unwrap_or_default(),
                                                total.total_tokens.unwrap_or_default(),
                                            ))
                                        });
                                        (key.unwrap_or_else(|| format!("offset:{offset}")), usage)
                                    });
                            }
                        }
                        "context_compacted" => event.compaction = Some("context_compacted"),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
        Ok(event)
    }
}

/// Return Codex message blocks and their recorded positional provenance.
pub fn codex_message_blocks(
    payload: &Value,
) -> Option<impl Iterator<Item = (&Value, Option<&str>)>> {
    if payload["type"] != "message" {
        return None;
    }
    let content = payload["content"].as_array()?;
    let metadata = payload["internal_chat_message_metadata_passthrough"]["content_item_metadata"]
        .as_array()
        .filter(|items| items.len() == content.len());
    Some(content.iter().enumerate().map(move |(index, block)| {
        let source = metadata.and_then(|items| items[index]["provenance"]["type"].as_str());
        (block, source)
    }))
}

#[derive(Default)]
pub struct IndexEvent<'a> {
    pub cwd: Option<Cow<'a, str>>,
    pub model: Option<&'a str>,
    pub request: Option<(String, Usage)>,
    pub compaction: Option<&'static str>,
}

#[derive(Deserialize)]
struct ClaudeMessage<'a> {
    id: Option<&'a str>,
    model: Option<&'a str>,
    usage: Option<RawUsage>,
}

#[derive(Deserialize)]
struct CodexIndex<'a> {
    #[serde(rename = "type", default)]
    kind: &'a str,
    #[serde(borrow)]
    cwd: Option<Cow<'a, str>>,
    model: Option<&'a str>,
    info: Option<CodexInfo>,
}

#[derive(Deserialize)]
struct CodexInfo {
    last_token_usage: Option<RawUsage>,
    total_token_usage: Option<RawUsage>,
}

#[derive(Deserialize)]
struct RawUsage {
    input_tokens: Option<i64>,
    output_tokens: Option<i64>,
    total_tokens: Option<i64>,
    cached_input_tokens: Option<i64>,
    cache_write_input_tokens: Option<i64>,
    reasoning_output_tokens: Option<i64>,
    cache_read_input_tokens: Option<i64>,
    cache_creation_input_tokens: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Usage {
    pub input: i64,
    pub cached: Option<i64>,
    pub output: i64,
}

impl Usage {
    fn claude(raw: RawUsage) -> Option<Self> {
        let uncached = nonnegative(raw.input_tokens)?;
        let cached = nonnegative(raw.cache_read_input_tokens);
        let writes = nonnegative(raw.cache_creation_input_tokens);
        Some(Self {
            input: uncached
                .checked_add(cached.unwrap_or_default())?
                .checked_add(writes.unwrap_or_default())?,
            output: nonnegative(raw.output_tokens)?,
            cached,
        })
    }

    fn codex(raw: RawUsage) -> Option<Self> {
        let input = nonnegative(raw.input_tokens)?;
        Some(Self {
            input,
            cached: nonnegative(raw.cached_input_tokens).filter(|cached| *cached <= input),
            output: nonnegative(raw.output_tokens)?,
        })
    }
}

pub(crate) fn claude_message_iteration_inputs(message: &RawValue) -> Option<Vec<i64>> {
    #[derive(Deserialize)]
    struct Metering {
        usage: Value,
    }

    let usage = serde_json::from_str::<Metering>(message.get()).ok()?.usage;
    let iterations = usage["iterations"].as_array()?;
    if iterations.len() < 2 {
        return None;
    }
    let input = |value: &Value| {
        Usage::claude(serde_json::from_value(value.clone()).ok()?).map(|usage| usage.input)
    };
    let inputs: Vec<_> = iterations
        .iter()
        .filter(|item| item["type"] == "message")
        .map(input)
        .collect::<Option<_>>()?;
    let sum = inputs.iter().copied().try_fold(0i64, i64::checked_add)?;
    (inputs.len() > 1 && sum == input(&usage)?).then_some(inputs)
}

fn nonnegative(value: Option<i64>) -> Option<i64> {
    value.filter(|value| *value >= 0)
}
