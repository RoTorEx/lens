use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::time::Duration;

use memchr::memmem;
use rusqlite::{Connection, OpenFlags};
use serde::Deserialize;
use serde_json::Value;

use crate::index::Session;
use crate::journal::{self, Client};

pub fn read(codex_home: &Path, sessions: &[Session]) -> HashMap<String, String> {
    let wanted: HashSet<_> = sessions
        .iter()
        .filter(|session| session.client == Client::Codex)
        .map(Session::native_id)
        .collect();
    let mut codex = codex_titles(codex_home, &wanted);
    sessions
        .iter()
        .filter_map(|session| {
            let name = match session.client {
                Client::Claude => claude_title(session),
                Client::Codex => codex
                    .remove(session.native_id())
                    .or_else(|| codex_first_message(session)),
            };
            name.map(|name| (session.key.clone(), name))
        })
        .collect()
}

#[derive(Deserialize)]
struct CodexEntry {
    id: String,
    thread_name: Option<String>,
}

fn codex_titles(home: &Path, wanted: &HashSet<&str>) -> HashMap<String, String> {
    let mut names = HashMap::new();
    if wanted.is_empty() {
        return names;
    }
    if let Ok(file) = File::open(home.join("session_index.jsonl")) {
        for bytes in BufReader::new(file).split(b'\n').map_while(Result::ok) {
            if let Ok(entry) = serde_json::from_slice::<CodexEntry>(&bytes)
                && wanted.contains(entry.id.as_str())
                && let Some(name) = entry.thread_name.as_deref().and_then(clean)
            {
                names.insert(entry.id, name);
            }
        }
    }
    if names.len() < wanted.len()
        && let Some(path) = codex_state(home)
        && let Ok(db) = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
    {
        let _ = db.busy_timeout(Duration::from_millis(80));
        if let Ok(mut query) = db
            .prepare("SELECT id, coalesce(nullif(trim(name), ''), title) FROM threads")
            .or_else(|_| db.prepare("SELECT id, title FROM threads"))
            && let Ok(rows) = query.query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
            })
        {
            for (id, title) in rows.flatten() {
                if wanted.contains(id.as_str())
                    && let Some(title) = title.as_deref().and_then(clean)
                {
                    names.entry(id).or_insert(title);
                }
            }
        }
    }
    names
}

fn codex_state(home: &Path) -> Option<PathBuf> {
    fs::read_dir(home)
        .ok()?
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name();
            let version = name
                .to_str()?
                .strip_prefix("state_")?
                .strip_suffix(".sqlite")?
                .parse::<u32>()
                .ok()?;
            entry
                .file_type()
                .ok()?
                .is_file()
                .then_some((version, entry.path()))
        })
        .max_by_key(|(version, _)| *version)
        .map(|(_, path)| path)
}

fn claude_title(session: &Session) -> Option<String> {
    let mut custom = None;
    let mut generated = None;
    let mut summary = None;
    let mut first_message = None;

    journal::scan(
        &session.path,
        session.stamp,
        0,
        session.offset,
        |_, line| {
            let candidate = [
                b"\"custom-title\"".as_slice(),
                b"\"ai-title\"",
                b"\"summary\"",
            ];
            if !candidate
                .iter()
                .any(|needle| memmem::find(line, needle).is_some())
                && (first_message.is_some() || memmem::find(line, b"\"user\"").is_none())
            {
                return Ok(());
            }
            let Ok(record) = serde_json::from_slice::<Value>(line) else {
                return Ok(());
            };
            if record.get("isSidechain").and_then(Value::as_bool) == Some(true) {
                return Ok(());
            }
            match record.get("type").and_then(Value::as_str) {
                Some("custom-title") => custom = field(&record, "customTitle").or(custom.take()),
                Some("ai-title") => generated = field(&record, "aiTitle").or(generated.take()),
                Some("summary") => summary = field(&record, "summary").or(summary.take()),
                Some("user") if first_message.is_none() => {
                    if record.get("isMeta").and_then(Value::as_bool) != Some(true)
                        && record.get("isCompactSummary").and_then(Value::as_bool) != Some(true)
                        && let Some(content) = record
                            .get("message")
                            .and_then(|message| message.get("content"))
                    {
                        first_message = user_text(content);
                    }
                }
                _ => {}
            }
            Ok(())
        },
    )
    .ok()?;

    custom.or(generated).or(summary).or(first_message)
}

fn codex_first_message(session: &Session) -> Option<String> {
    let file = File::open(&session.path).ok()?;
    for line in BufReader::new(file).split(b'\n').map_while(Result::ok) {
        if memmem::find(&line, b"\"user_message\"").is_none() {
            continue;
        }
        let Ok(record) = serde_json::from_slice::<Value>(&line) else {
            continue;
        };
        if record.get("type").and_then(Value::as_str) == Some("event_msg")
            && let Some(payload) = record.get("payload")
            && payload.get("type").and_then(Value::as_str) == Some("user_message")
            && let Some(title) = field(payload, "message")
        {
            return Some(title);
        }
    }
    None
}

fn user_text(value: &Value) -> Option<String> {
    let message = |text: &str| {
        let text = text.trim_start();
        if text.starts_with("<system-reminder>") || text.starts_with("<local-command-") {
            None
        } else {
            clean(text)
        }
    };
    if let Some(text) = value.as_str() {
        return message(text);
    }
    value.as_array()?.iter().find_map(|block| {
        (block.get("type").and_then(Value::as_str) == Some("text"))
            .then(|| block.get("text").and_then(Value::as_str).and_then(message))
            .flatten()
    })
}

fn field(record: &Value, name: &str) -> Option<String> {
    record.get(name).and_then(Value::as_str).and_then(clean)
}

fn clean(value: &str) -> Option<String> {
    let prefix = &value[..value.floor_char_boundary(value.len().min(1_024))];
    let words = prefix.split_whitespace().collect::<Vec<_>>().join(" ");
    (!words.is_empty()).then(|| crate::label(&words, 160))
}
