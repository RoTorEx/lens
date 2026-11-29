use std::fs::{File, OpenOptions};
use std::io::{self, Read};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;

use chrono::DateTime;
use memchr::memmem;
use serde::Deserialize;
use sha2::{Digest, Sha256};

use super::{Event, Kind, Origin};
use crate::journal::Client;

// The installed hook writer retains the current file and one rotation.
const FILE_LIMIT: u64 = 1024 * 1024;

#[derive(Default)]
pub(super) struct HookLog {
    pub events: Vec<Event>,
    readable: bool,
    incomplete: bool,
}

impl HookLog {
    pub fn read(home: &Path, client: Client, native_id: &str) -> Self {
        let root = home.join(".local/state/agent-harness");
        let mut log = Self::default();
        let lock = match open_private(&root.join("events.lock")) {
            Ok(lock) => lock,
            Err(_) => {
                return Self {
                    incomplete: true,
                    ..log
                };
            }
        };
        if lock
            .as_ref()
            .is_some_and(|file| file.try_lock_shared().is_err())
        {
            return Self {
                incomplete: true,
                ..log
            };
        }

        // Freeze the files and their lengths under the writer's lock. Reading
        // from these descriptors also works if the writer rotates afterwards.
        let mut files = Vec::new();
        for name in ["events.jsonl.1", "events.jsonl"] {
            match open_private(&root.join(name)).and_then(|file| {
                file.map(|file| file.metadata().map(|meta| (file, meta.len())))
                    .transpose()
            }) {
                Ok(Some(file)) => files.push(file),
                Ok(None) => {}
                Err(_) => log.incomplete = true,
            }
        }
        drop(lock);
        let digest = format!("{:x}", Sha256::digest(native_id.as_bytes()));
        let key = &digest[..32];
        let finder = memmem::Finder::new(key.as_bytes());
        for (file, length) in files {
            let size = length.min(FILE_LIMIT) as usize;
            let mut data = Vec::with_capacity(size);
            if file.take(size as u64).read_to_end(&mut data).is_err() {
                log.incomplete = true;
                continue;
            }
            log.readable = true;
            log.incomplete |=
                data.len() as u64 != length || (!data.is_empty() && !data.ends_with(b"\n"));
            let complete = memchr::memrchr(b'\n', &data).map(|end| &data[..end]);
            for line in complete
                .into_iter()
                .flat_map(|data| data.split(|&byte| byte == b'\n'))
            {
                if finder.find(line).is_none() {
                    continue;
                }
                let Ok(row) = serde_json::from_slice::<Record<'_>>(line) else {
                    log.incomplete = true;
                    continue;
                };
                if row.client == client.id()
                    && row.session == Some(key)
                    && let Ok(at) = DateTime::parse_from_rfc3339(row.at)
                    && let Some(label) = row.label()
                {
                    log.events.push(Event::point(
                        native_id,
                        at.timestamp_millis(),
                        Kind::Hook,
                        label,
                        Origin::Harness,
                    ));
                }
            }
        }
        log
    }

    pub fn coverage(&self) -> String {
        match (self.readable, self.incomplete, self.events.len()) {
            (false, false, _) => "No local hook log".into(),
            (false, true, _) => "Local hook log unavailable · refresh to retry".into(),
            (_, true, n) => format!("{n} observed · local hook log incomplete"),
            (_, false, 0) => "No matching events in retained hook log".into(),
            (_, false, n) => format!("{n} observed in local hook log"),
        }
    }

    pub fn status(&self) -> &'static str {
        match (self.readable, self.incomplete) {
            (true, false) => "available",
            (true, true) => "partial",
            (false, true) => "unavailable",
            (false, false) => "missing",
        }
    }
}

fn open_private(path: &Path) -> io::Result<Option<File>> {
    let file = match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
    {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let meta = file.metadata()?;
    if !meta.is_file() || meta.uid() != unsafe { libc::getuid() } || meta.mode() & 0o077 != 0 {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "expected a private hook file",
        ));
    }
    Ok(Some(file))
}

#[derive(Deserialize)]
struct Record<'a> {
    at: &'a str,
    client: &'a str,
    #[serde(default)]
    session: Option<&'a str>,
    event: &'a str,
    status: Option<&'a str>,
    installed: Option<&'a str>,
    snapshot: Option<&'a str>,
    guide: Option<&'a str>,
    decision: Option<&'a str>,
    reason: Option<&'a str>,
    guides: Option<u64>,
}

impl Record<'_> {
    fn label(&self) -> Option<String> {
        match self.event {
            "harness_check" => {
                let status = self
                    .status
                    .filter(|value| matches!(*value, "match" | "drift" | "unavailable"))?;
                let mut label = format!("Harness rules · {status}");
                for (source, version) in
                    [("installed", self.installed), ("snapshot", self.snapshot)]
                {
                    if let Some(version) = version.and_then(rule_version) {
                        label.push_str(&format!(" · {source} {version}"));
                    }
                }
                Some(label)
            }
            "guide_loaded" => self
                .guide
                .filter(|name| guide_path(name))
                .map(|name| format!("Guide read · {name}")),
            "git_guard" => {
                let decision = self
                    .decision
                    .filter(|value| matches!(*value, "blocked" | "ask" | "notice"))?;
                let reason = self
                    .reason
                    .filter(|reason| {
                        matches!(
                            *reason,
                            "force-push"
                                | "hard-reset"
                                | "force-clean"
                                | "discard-worktree"
                                | "stash"
                                | "rebase"
                                | "push"
                        )
                    })
                    .unwrap_or("Git command");
                Some(format!("Git guard · {reason} · {decision}"))
            }
            "compaction_restored" => Some(match self.guides {
                Some(0) => "Post-compaction hook · no guide reminder".into(),
                Some(n) => format!("Post-compaction guide reminder · {n} referenced"),
                None => "Post-compaction hook".into(),
            }),
            _ => None,
        }
    }
}

fn rule_version(value: &str) -> Option<&str> {
    let (date, revision) = value.split_once('.')?;
    chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()?;
    (!revision.is_empty() && revision.len() <= 10 && revision.bytes().all(|n| n.is_ascii_digit()))
        .then_some(value)
}

fn guide_path(value: &str) -> bool {
    let Some((group, _)) = value.split_once('/') else {
        return false;
    };
    value.len() <= 200
        && matches!(group, "guides" | "tools" | "skills")
        && value.split('/').all(|part| {
            !matches!(part, "" | "." | "..")
                && part.bytes().all(|byte| {
                    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b' ')
                })
        })
}
