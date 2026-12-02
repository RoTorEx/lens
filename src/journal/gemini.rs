//! Gemini CLI chat journals contain replacement messages and transcript edits.
//! Keep just the identifiers and usage needed to project the final conversation.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read};
use std::path::Path;

use anyhow::Result;
use chrono::DateTime;
use serde::Deserialize;
use serde_json::value::RawValue;

use super::{FileStamp, IndexEvent, Usage};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Header {
    session_id: String,
    project_hash: String,
    kind: Option<String>,
}

impl Header {
    fn main_id(self) -> io::Result<Option<String>> {
        if self.session_id.is_empty()
            || self.session_id.chars().any(char::is_control)
            || self.project_hash.is_empty()
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid Gemini header",
            ));
        }
        Ok((self.kind.as_deref() != Some("subagent")).then_some(self.session_id))
    }

    fn verify(bytes: &[u8], key: &str) -> io::Result<()> {
        let header: Self = serde_json::from_slice(bytes)?;
        if header
            .main_id()?
            .as_deref()
            .is_some_and(|id| key.strip_prefix("gemini:") == Some(id))
        {
            return Ok(());
        }
        Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Gemini session identity changed",
        ))
    }
}

/// File names only carry the first eight characters of the session identifier.
pub(crate) fn session_id(path: &Path) -> io::Result<Option<String>> {
    let mut reader = BufReader::new(File::open(path)?);
    let header: Header = if legacy(path) {
        serde_json::from_reader(reader)?
    } else {
        let mut line = Vec::new();
        loop {
            line.clear();
            if reader.read_until(b'\n', &mut line)? == 0 || !line.ends_with(b"\n") {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "incomplete Gemini header",
                ));
            }
            if !line.iter().all(u8::is_ascii_whitespace) {
                break serde_json::from_slice(&line)?;
            }
        }
    };
    header.main_id()
}

fn legacy(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext == "json")
}

#[derive(Deserialize)]
struct Tokens {
    input: Option<i64>,
    cached: Option<i64>,
    output: Option<i64>,
    thoughts: Option<i64>,
}

impl Tokens {
    fn usage(&self) -> Option<Usage> {
        let input = self.input.filter(|&n| n >= 0)?;
        let visible = self.output.filter(|&n| n >= 0)?;
        let thoughts = self.thoughts.unwrap_or(0);
        // Input includes cache. The provider total also includes tool-prompt tokens.
        // Generated tokens comprise visible candidates and separately reported thoughts.
        Some(Usage {
            input,
            cached: self.cached.filter(|&n| (0..=input).contains(&n)),
            output: visible.checked_add((thoughts >= 0).then_some(thoughts)?)?,
        })
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Metadata<'a> {
    start_time: Option<String>,
    last_updated: Option<String>,
    #[serde(borrow)]
    messages: Option<Vec<&'a RawValue>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Patch {
    remove_ids: Option<Vec<String>>,
    order_ids: Option<Vec<String>>,
}

#[derive(Deserialize)]
struct Record<'a> {
    id: Option<String>,
    #[serde(rename = "type")]
    kind: Option<String>,
    model: Option<String>,
    timestamp: Option<String>,
    tokens: Option<Tokens>,
    #[serde(rename = "startTime")]
    start_time: Option<String>,
    #[serde(rename = "lastUpdated")]
    last_updated: Option<String>,
    #[serde(borrow)]
    messages: Option<Vec<&'a RawValue>>,
    #[serde(borrow, rename = "$set")]
    set: Option<Metadata<'a>>,
    #[serde(rename = "$patch")]
    patch: Option<Patch>,
    #[serde(rename = "$rewindTo")]
    rewind: Option<String>,
}

#[derive(Default)]
struct Conversation {
    messages: HashMap<String, Message>,
    // The writer uses the current display order to identify suffixes to rewind.
    order: Vec<String>,
    started: Option<i64>,
    updated: Option<i64>,
    bad_records: i64,
}

struct Message {
    offset: i64,
    at: Option<i64>,
    model: Option<String>,
    usage: Option<Usage>,
}

fn timestamp(value: Option<&str>) -> Option<i64> {
    DateTime::parse_from_rfc3339(value?)
        .ok()
        .map(|t| t.timestamp_millis())
}

impl Conversation {
    fn message(&mut self, offset: i64, row: Record<'_>) {
        let Some(id) = row.id.filter(|id| !id.is_empty()) else {
            return;
        };
        let usage = (row.kind.as_deref() == Some("gemini"))
            .then(|| row.tokens.as_ref().and_then(Tokens::usage))
            .flatten();
        let offset = self.messages.get(&id).map_or_else(
            || {
                self.order.push(id.clone());
                offset
            },
            |prior| prior.offset,
        );
        self.messages.insert(
            id,
            Message {
                offset,
                at: timestamp(row.timestamp.as_deref()),
                model: row.model,
                usage,
            },
        );
    }

    fn metadata(&mut self, metadata: Metadata<'_>, source: &[u8], offset: i64) {
        if let Some(at) = timestamp(metadata.start_time.as_deref()) {
            self.started = Some(at);
        }
        if let Some(at) = timestamp(metadata.last_updated.as_deref()) {
            self.updated = Some(at);
        }
        if let Some(messages) = metadata.messages {
            for raw in messages {
                // RawValue borrows its original JSON slice. This is the message's
                // physical byte position even inside a pretty-printed legacy file.
                let delta = raw.get().as_ptr() as usize - source.as_ptr() as usize;
                match serde_json::from_str(raw.get()) {
                    Ok(row) => self.message(offset + delta as i64, row),
                    Err(_) => self.bad_records += 1,
                }
            }
        }
    }

    fn edit(&mut self, patch: Patch) {
        if let Some(remove) = patch.remove_ids {
            for id in remove {
                self.messages.remove(&id);
            }
            self.order.retain(|id| self.messages.contains_key(id));
        }
        if let Some(order) = patch.order_ids {
            let ids: HashSet<_> = order.iter().collect();
            self.order.retain(|id| !ids.contains(id));
            let mut seen = HashSet::new();
            self.order.extend(
                order
                    .into_iter()
                    .filter(|id| self.messages.contains_key(id) && seen.insert(id.clone())),
            );
        }
        // Content and tool-result patches leave native usage untouched.
    }

    fn line(&mut self, source: &[u8], offset: i64, row: Record<'_>) {
        if let Some(id) = row.rewind {
            let cutoff = self.order.iter().position(|v| v == &id).unwrap_or(0);
            for removed in self.order.drain(cutoff..) {
                self.messages.remove(&removed);
            }
        } else if let Some(patch) = row.patch {
            self.edit(patch);
        } else if row.id.is_some() {
            self.message(offset, row);
        } else if let Some(update) = row.set {
            if update.messages.is_some() {
                self.messages.clear();
                self.order.clear();
            }
            self.metadata(update, source, offset);
        } else {
            self.metadata(
                Metadata {
                    start_time: row.start_time,
                    last_updated: row.last_updated,
                    messages: row.messages,
                },
                source,
                offset,
            );
        }
    }
}

/// Emit each surviving native ID once, at its first observed byte position.
pub(crate) fn scan(
    path: &Path,
    stamp: FileStamp,
    key: &str,
    mut visit: impl FnMut(i64, Option<i64>, IndexEvent<'_>) -> Result<()>,
) -> Result<(i64, i64)> {
    let mut state = Conversation::default();
    let offset = if legacy(path) {
        let mut file = File::open(path)?;
        let check = |file: &File| -> io::Result<()> {
            if FileStamp::from_meta(&file.metadata()?) != stamp {
                return Err(io::Error::new(
                    io::ErrorKind::Interrupted,
                    "Gemini journal changed during the read",
                ));
            }
            Ok(())
        };
        check(&file)?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        check(&file)?;
        Header::verify(&bytes, key)?;
        let row: Record<'_> = serde_json::from_slice(&bytes).map_err(io::Error::from)?;
        state.line(&bytes, 0, row);
        stamp.size
    } else {
        let mut header_seen = false;
        let offset = super::scan(path, stamp, 0, stamp.size, |offset, bytes| {
            if !header_seen {
                Header::verify(bytes, key)?;
                header_seen = true;
            }
            match serde_json::from_slice(bytes) {
                Ok(row) => state.line(bytes, offset, row),
                Err(_) => state.bad_records += 1,
            }
            Ok(())
        })?;
        if !header_seen {
            return Err(
                io::Error::new(io::ErrorKind::UnexpectedEof, "incomplete Gemini header").into(),
            );
        }
        offset
    };
    visit(0, state.started, IndexEvent::default())?;
    visit(offset, state.updated, IndexEvent::default())?;
    let mut messages: Vec<_> = state.messages.into_iter().collect();
    messages.sort_unstable_by_key(|(_, m)| m.offset);
    for (id, message) in messages {
        visit(
            message.offset,
            message.at,
            IndexEvent {
                model: message.model.as_deref(),
                request: message.usage.map(|u| (id, u)),
                ..IndexEvent::default()
            },
        )?;
    }
    Ok((offset, state.bad_records))
}

pub(crate) fn project_root(path: &Path) -> Option<String> {
    let marker = path.parent()?.parent()?.join(".project_root");
    let meta = fs::symlink_metadata(&marker).ok()?;
    if !meta.is_file() || meta.len() > 4096 {
        return None;
    }
    let value = fs::read_to_string(marker).ok()?;
    let path = value.trim_end_matches(['\r', '\n']);
    (Path::new(path).is_absolute() && !path.chars().any(char::is_control)).then(|| path.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn row(id: &str, input: i64) -> Value {
        json!({"id":id,"type":"gemini","timestamp":"2026-07-20T12:00:00Z","model":"fixture",
               "tokens":{"input":input,"cached":9,"output":5,"thoughts":2,"tool":4,"total":input+11}})
    }

    fn samples(path: &Path) -> (Vec<(String, Usage, i64)>, i64, i64) {
        let stamp = FileStamp::from_meta(&fs::metadata(path).unwrap());
        let mut out = Vec::new();
        let key = format!("gemini:{}", session_id(path).unwrap().unwrap());
        let (offset, bad) = scan(path, stamp, &key, |position, _, ev| {
            if let Some((id, usage)) = ev.request {
                out.push((id, usage, position));
            }
            Ok(())
        })
        .unwrap();
        (out, offset, bad)
    }

    #[test]
    fn replacements_edits_and_rewinds_follow_the_native_message_ids() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("session-synthetic.jsonl");
        let header = json!({"sessionId":"fixture-private-id","projectHash":"test","kind":"main"});
        let mut rows = vec![
            header.to_string(),
            row("a", 35).to_string(),
            row("b", 60).to_string(),
            row("c", 81).to_string(),
            row("a", 23).to_string(),
            json!({"id":"b","type":"gemini","model":"fixture","toolCalls":[]}).to_string(),
            json!({"$patch":{"id":"a","content":"new visible text","tokens":{"input":9999}}})
                .to_string(),
            "malformed fixture".to_owned(),
        ];
        fs::write(&file, rows.join("\n") + "\n{}").unwrap();
        let (initial, offset, bad) = samples(&file);
        assert_eq!(bad, 1);
        assert_eq!(offset, fs::metadata(&file).unwrap().len() as i64 - 2);
        assert_eq!(
            initial
                .iter()
                .map(|(id, _, _)| id.as_str())
                .collect::<Vec<_>>(),
            ["a", "c"]
        );
        assert_eq!(
            initial[0].1,
            Usage {
                input: 23,
                cached: Some(9),
                output: 7
            }
        );
        assert_eq!(initial[0].2, rows[0].len() as i64 + 1);
        rows.extend([
            json!({"$patch":{"orderIds":["c","b"]}}).to_string(),
            json!({"$rewindTo":"b"}).to_string(),
            json!({"$patch":{"removeIds":["c"]}}).to_string(),
        ]);
        fs::write(&file, rows.join("\n") + "\n").unwrap();
        assert_eq!(samples(&file).0.len(), 1);
        rows.extend([json!({"$rewindTo":"missing"}).to_string(),
                     json!({"$set":{"messages":[row("z",25),row("d",30)],"lastUpdated":"2026-07-20T12:03:00Z"}}).to_string()]);
        fs::write(&file, rows.join("\n") + "\n").unwrap();
        let restored = samples(&file).0;
        assert_eq!(
            restored
                .iter()
                .map(|(id, _, _)| id.as_str())
                .collect::<Vec<_>>(),
            ["z", "d"]
        );
        assert!(restored[0].2 < restored[1].2);
        assert_eq!(
            session_id(&file).unwrap().as_deref(),
            Some("fixture-private-id")
        );
    }

    #[test]
    fn pretty_legacy_json_keeps_physical_positions_and_skips_unmetered_rows() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("session-synthetic.json");
        let content=serde_json::to_string_pretty(&json!({"sessionId":"legacy","projectHash":"fixture",
            "messages":[json!({"id":"user-1","type":"user","content":"private fixture"}),row("one",23),
                        json!({"id":"empty","type":"gemini","tokens":{"total":123}}),row("two",75)]})).unwrap();
        fs::write(&file, &content).unwrap();
        let (calls, offset, bad) = samples(&file);
        assert_eq!(bad, 0);
        assert_eq!(calls.len(), 2);
        assert_eq!(
            calls[0].1,
            Usage {
                input: 23,
                cached: Some(9),
                output: 7
            }
        );
        assert!(calls[0].2 < calls[1].2);
        for (id, _, pos) in calls {
            let matched = serde_json::Deserializer::from_str(&content[pos as usize..])
                .into_iter::<Value>()
                .next()
                .unwrap()
                .unwrap();
            assert_eq!(matched["id"], id);
        }
        assert_eq!(offset, content.len() as i64);
        assert_eq!(session_id(&file).unwrap().as_deref(), Some("legacy"));
    }

    #[test]
    fn opening_a_replaced_path_cannot_import_the_new_chat_under_its_old_id() {
        use crate::{
            index::Index,
            journal::{Client, Discovery, Journal},
        };

        for extension in ["jsonl", "json"] {
            let tmp = tempfile::tempdir().unwrap();
            let root = tmp.path();
            let chats = root.join(".gemini/tmp/project/chats");
            fs::create_dir_all(&chats).unwrap();
            let path = chats.join(format!("session-prefix.{extension}"));
            let write = |id: &str, input| {
                let mut header = json!({"sessionId":id,"projectHash":"example"});
                let message = row("A", input);
                let contents = if extension == "json" {
                    header["messages"] = json!([message]);
                    header.to_string()
                } else {
                    format!("{header}\n{message}\n")
                };
                fs::write(&path, contents).unwrap();
            };
            let discover = || Discovery {
                journals: vec![Journal {
                    client: Client::Gemini,
                    path: path.clone(),
                    key: format!("gemini:{}", session_id(&path).unwrap().unwrap()),
                    stamp: FileStamp::from_meta(&fs::metadata(&path).unwrap()),
                }],
                roots_found: 1,
                unreadable: 0,
            };
            write("same-prefix-old", 23);
            let mut index = Index::open(&root.join("lens.db")).unwrap();
            assert_eq!(index.refresh(&discover()).unwrap().unreadable, 0);
            let old = "gemini:same-prefix-old";
            write("same-prefix-new", 77);
            assert!(index.refresh_session(old).is_err());
            assert_eq!(index.timeline(old).unwrap().1[0].usage.input, 23);
            assert_eq!(index.refresh(&discover()).unwrap().unreadable, 0);
            assert!(index.timeline(old).is_err());
            assert_eq!(
                index.timeline("gemini:same-prefix-new").unwrap().1[0]
                    .usage
                    .input,
                77
            );
        }
    }
}
