use std::collections::{HashMap, HashSet};
use std::fs::{DirBuilder, OpenOptions};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use rusqlite::{Connection, OptionalExtension, Row, TransactionBehavior, params};

use crate::journal::{self, Client, Discovery, FileStamp, Journal, Usage, providers};
use crate::startup::{Baseline, Snapshot};

const SESSION_FIELDS: &str = "
    key TEXT PRIMARY KEY,
    client TEXT NOT NULL CHECK (client IN ('codex', 'claude', 'qwen', 'kimi', 'antigravity', 'gemini')),
    path TEXT NOT NULL,
    dev INTEGER NOT NULL,
    ino INTEGER NOT NULL,
    size INTEGER NOT NULL,
    mtime INTEGER NOT NULL,
    mtime_ns INTEGER NOT NULL,
    changed_at_ns INTEGER NOT NULL DEFAULT 0,
    offset INTEGER NOT NULL DEFAULT 0,
    started INTEGER,
    ended INTEGER,
    cwd TEXT,
    model TEXT,
    bad_records INTEGER NOT NULL DEFAULT 0,
    reader INTEGER NOT NULL DEFAULT 0";

const SCHEMA: &str = "
CREATE TABLE requests (
    session TEXT NOT NULL REFERENCES sessions(key) ON DELETE CASCADE,
    sample TEXT NOT NULL,
    offset INTEGER NOT NULL,
    at INTEGER,
    model TEXT,
    input INTEGER NOT NULL,
    cached INTEGER,
    output INTEGER NOT NULL,
    PRIMARY KEY (session, sample)
) WITHOUT ROWID;
CREATE INDEX requests_timeline ON requests(session, offset);
CREATE TABLE compactions (
    session TEXT NOT NULL REFERENCES sessions(key) ON DELETE CASCADE,
    offset INTEGER NOT NULL,
    kind TEXT NOT NULL,
    at INTEGER,
    PRIMARY KEY (session, offset)
) WITHOUT ROWID;";

const STARTUP_SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS startup_baselines (
    id INTEGER PRIMARY KEY,
    snapshot TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS session_facts (
    session TEXT PRIMARY KEY REFERENCES sessions(key) ON DELETE CASCADE,
    revision TEXT NOT NULL,
    data TEXT
);
CREATE TABLE IF NOT EXISTS subagent_facts (
    session TEXT PRIMARY KEY REFERENCES sessions(key) ON DELETE CASCADE,
    revision TEXT NOT NULL,
    data TEXT
);";

/// Stored figures of whole logs: of the session itself, or of its subagents.
#[derive(Clone, Copy)]
pub enum Facts {
    Session,
    Subagents,
}

impl Facts {
    fn name(self) -> &'static str {
        match self {
            Self::Session => "session_facts",
            Self::Subagents => "subagent_facts",
        }
    }
}

pub struct Index {
    db: Connection,
}

#[derive(Debug)]
pub(crate) enum SessionLookupError {
    Missing(String),
    Ambiguous { id: String, example: String },
}

impl std::fmt::Display for SessionLookupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Missing(id) => write!(f, "session {id:?} was not found"),
            Self::Ambiguous { id, example } => write!(
                f,
                "session ID {id:?} is ambiguous; use the full ID (for example {example})"
            ),
        }
    }
}

impl std::error::Error for SessionLookupError {}

pub struct Refresh {
    pub unreadable: usize,
}

pub struct Overview {
    pub sessions: Vec<Session>,
    pub empty: usize,
    pub bad_records: i64,
}

#[derive(Default)]
pub struct InputSeries {
    pub inputs: Vec<i64>,
    pub period_requests: usize,
    pub period_input: i64,
    pub period_cached: i64,
    pub period_cache_input: i64,
}

#[derive(Clone)]
pub struct Session {
    pub key: String,
    pub client: Client,
    pub path: PathBuf,
    pub stamp: FileStamp,
    pub offset: i64,
    pub started: Option<i64>,
    pub ended: Option<i64>,
    pub last_request: Option<i64>,
    pub cwd: Option<String>,
    pub model: Option<String>,
    pub bad_records: i64,
    pub requests: i64,
    pub peak: Option<i64>,
    pub cached: i64,
    pub input_with_cache_counts: i64,
    pub compactions: i64,
}

impl Session {
    pub fn native_id(&self) -> &str {
        self.key.split_once(':').map_or(&self.key, |(_, id)| id)
    }

    pub fn short_id(&self) -> &str {
        let id = self.native_id();
        id.get(id.len().saturating_sub(12)..).unwrap_or(id)
    }

    pub fn project(&self) -> &str {
        self.cwd
            .as_deref()
            .and_then(|cwd| Path::new(cwd).file_name())
            .and_then(|name| name.to_str())
            .unwrap_or("—")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub sample: String,
    pub offset: i64,
    pub at: Option<i64>,
    pub model: Option<String>,
    pub usage: Usage,
}

/// A session with its requests and compaction offsets, in journal order.
pub type Timeline = (Session, Vec<Request>, Vec<i64>);

pub struct ReviewInput {
    pub timelines: Vec<(Session, Vec<Request>, Vec<i64>)>,
    pub compactions: Vec<(String, i64)>,
    pub undated_requests: i64,
    pub empty_usage_samples: i64,
    pub baselines: Vec<Baseline>,
    pub unreadable_baselines: usize,
}

struct Checkpoint {
    path: String,
    stamp: FileStamp,
    reader: i64,
}

impl Checkpoint {
    fn is_current(&self, journal: &Journal) -> bool {
        self.stamp == journal.stamp && self.reader == journal.client.reader()
    }
}

const SESSION_COLUMNS: &str = "
    s.key, s.client, s.path, s.dev, s.ino, s.size, s.mtime, s.mtime_ns, s.offset,
    s.started, s.ended, s.cwd, s.model, s.bad_records,
    count(r.sample), max(r.input), coalesce(sum(r.cached), 0),
    coalesce(sum(CASE WHEN r.cached IS NOT NULL THEN r.input END), 0),
    (SELECT count(*) FROM compactions c WHERE c.session = s.key), max(r.at), s.changed_at_ns";

pub(crate) fn open_local(path: &Path) -> Result<Connection> {
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(parent)
            .with_context(|| format!("create index directory {}", parent.display()))?;
    }
    // Seed the file with private permissions before SQLite opens it.
    OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(path)
        .with_context(|| format!("open index {}", path.display()))?;
    let db = Connection::open(path)?;
    db.busy_timeout(Duration::from_secs(30))?;
    db.pragma_update(None, "foreign_keys", true)?;
    Ok(db)
}

pub(crate) fn check_foreign_keys(db: &Connection) -> Result<()> {
    let broken = db
        .query_row("PRAGMA foreign_key_check", [], |row| {
            row.get::<_, String>(0)
        })
        .optional()?;
    if let Some(table) = broken {
        bail!("invalid foreign key in {table}");
    }
    Ok(())
}

fn has_session_column(db: &Connection, name: &str) -> rusqlite::Result<bool> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('sessions') WHERE name = ?1)",
        [name],
        |row| row.get(0),
    )
}

impl Index {
    pub fn open(path: &Path) -> Result<Self> {
        let mut db = open_local(path)?;
        db.pragma_update(None, "foreign_keys", false)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        match tx.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))? {
            0 => {
                tx.execute_batch(&format!("CREATE TABLE sessions ({SESSION_FIELDS});"))?;
                tx.execute_batch(SCHEMA)?;
            }
            1..=3 => {
                // Early v1 databases did not have a revision stamp.
                if !has_session_column(&tx, "changed_at_ns")? {
                    tx.execute_batch(
                        "ALTER TABLE sessions ADD COLUMN changed_at_ns INTEGER NOT NULL DEFAULT 0;",
                    )?;
                }
                // Rebuild the parent in place without firing its cascading deletes.
                tx.execute_batch(&format!("CREATE TABLE sessions_new ({SESSION_FIELDS});"))?;
                tx.execute_batch(
                    "INSERT INTO sessions_new
                         (key, client, path, dev, ino, size, mtime, mtime_ns, changed_at_ns,
                          offset, started, ended, cwd, model, bad_records)
                     SELECT key, client, path, dev, ino, size, mtime, mtime_ns, changed_at_ns,
                            offset, started, ended, cwd, model, bad_records FROM sessions;
                     DROP TABLE sessions;
                     ALTER TABLE sessions_new RENAME TO sessions;",
                )?;
                check_foreign_keys(&tx)?;
            }
            // Lens 0.5.0 opens version 4 only and ignores this column. A journal
            // that it reindexes falls back to 0 and is read again here.
            4 => {
                if !has_session_column(&tx, "reader")? {
                    tx.execute_batch(
                        "ALTER TABLE sessions ADD COLUMN reader INTEGER NOT NULL DEFAULT 0;",
                    )?;
                }
            }
            version => bail!("unsupported Lens index version {version}"),
        }
        tx.execute_batch(STARTUP_SCHEMA)?;
        tx.pragma_update(None, "user_version", 4)?;
        tx.commit()?;
        db.pragma_update(None, "foreign_keys", true)?;
        Ok(Self { db })
    }

    pub(crate) fn path(&self) -> Result<&Path> {
        self.db
            .path()
            .map(Path::new)
            .context("index has no backing file")
    }

    pub fn save_baseline(&self, snapshot: &Snapshot) -> Result<i64> {
        let json = serde_json::to_string(snapshot)?;
        self.db.execute(
            "INSERT INTO startup_baselines (snapshot) VALUES (?1)",
            [json],
        )?;
        Ok(self.db.last_insert_rowid())
    }

    pub(crate) fn save_baseline_once(&mut self, snapshot: &Snapshot) -> Result<i64> {
        let json = serde_json::to_string(snapshot)?;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let existing: Option<i64> = tx
            .query_row(
                "SELECT id FROM startup_baselines WHERE snapshot = ?1 ORDER BY id DESC LIMIT 1",
                [&json],
                |row| row.get(0),
            )
            .optional()?;
        let id = if let Some(id) = existing {
            id
        } else {
            tx.execute(
                "INSERT INTO startup_baselines (snapshot) VALUES (?1)",
                [json],
            )?;
            tx.last_insert_rowid()
        };
        tx.commit()?;
        Ok(id)
    }

    pub(crate) fn read_baselines(&self) -> Result<(Vec<Baseline>, usize)> {
        let mut statement = self
            .db
            .prepare("SELECT id, snapshot FROM startup_baselines ORDER BY id DESC")?;
        let mut rows = statement.query([])?;
        let mut result = Vec::new();
        let mut unreadable = 0;
        while let Some(row) = rows.next()? {
            let parsed: Result<_> = (|| {
                let json: String = row.get(1)?;
                Ok(Baseline {
                    id: row.get(0)?,
                    snapshot: serde_json::from_str(&json)
                        .context("read a saved startup baseline")?,
                })
            })();
            match parsed {
                Ok(baseline) => result.push(baseline),
                Err(_) => unreadable += 1,
            }
        }
        Ok((result, unreadable))
    }

    pub fn refresh(&mut self, discovery: &Discovery) -> Result<Refresh> {
        let mut unreadable = discovery.unreadable;
        let mut tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut present = HashSet::new();
        for journal in &discovery.journals {
            present.insert(journal.key.as_str());
            let existing = checkpoint(&tx, &journal.key)?;
            if let Some(old) = &existing
                && old.is_current(journal)
            {
                let path = utf8_path(&journal.path)?;
                if old.path != path {
                    tx.execute(
                        "UPDATE sessions SET path = ?1 WHERE key = ?2",
                        params![path, journal.key],
                    )?;
                }
                continue;
            }

            let mut savepoint = tx.savepoint()?;
            match import(&savepoint, journal) {
                Ok(()) => savepoint.commit()?,
                Err(error) if error.downcast_ref::<std::io::Error>().is_some() => {
                    unreadable += 1;
                    savepoint.rollback()?;
                }
                Err(error) => return Err(error),
            }
        }

        // Rebuild the visible inventory only after a complete directory walk.
        // With a partial or unavailable inventory, keep the last known sessions.
        if discovery.unreadable == 0 && discovery.roots_found > 0 {
            let obsolete = {
                let mut stmt = tx.prepare("SELECT key FROM sessions")?;
                let observed = stmt.query_map([], |row| row.get::<_, String>(0))?;
                observed
                    .collect::<rusqlite::Result<Vec<_>>>()?
                    .into_iter()
                    .filter(|id| !present.contains(id.as_str()))
                    .collect::<Vec<_>>()
            };
            let mut remove = tx.prepare("DELETE FROM sessions WHERE key = ?1")?;
            for id in obsolete {
                remove.execute([id])?;
            }
        }
        tx.commit()?;
        Ok(Refresh { unreadable })
    }

    pub fn overview(
        &self,
        since: Option<i64>,
        client: Option<Client>,
        most_recent_first: bool,
    ) -> Result<Overview> {
        let rank = if most_recent_first {
            "max(r.at)"
        } else {
            "max(r.input)"
        };
        let mut stmt = self.db.prepare(&format!(
            "SELECT {SESSION_COLUMNS}
               FROM sessions s LEFT JOIN requests r ON r.session = s.key
              WHERE (?1 IS NULL OR coalesce(s.ended, s.mtime * 1000) >= ?1)
                AND (?2 IS NULL OR s.client = ?2)
              GROUP BY s.key
              ORDER BY {rank} DESC, s.ended DESC, s.key"
        ))?;
        let found = stmt.query_map(params![since, client.map(Client::id)], read_session)?;
        let mut report = Overview {
            sessions: Vec::new(),
            empty: 0,
            bad_records: 0,
        };
        for row in found {
            let session = row?;
            report.bad_records += session.bad_records;
            if session.requests == 0 {
                report.empty += 1;
            } else {
                report.sessions.push(session);
            }
        }
        Ok(report)
    }

    /// Read the overview and its series from the same index revision.
    pub fn dashboard_input(
        &self,
        since: Option<i64>,
        until: i64,
        client: Option<Client>,
    ) -> Result<(Overview, std::collections::HashMap<String, InputSeries>)> {
        let snapshot = self.db.unchecked_transaction()?;
        let overview = self.overview(since, client, true)?;
        let series = self.input_series(since, until, client)?;
        snapshot.commit()?;
        Ok((overview, series))
    }

    /// Sessions active since `since` with their full request timelines and
    /// compaction offsets, read from one index revision.
    pub fn period_timelines(
        &self,
        since: Option<i64>,
        client: Option<Client>,
    ) -> Result<Vec<Timeline>> {
        let snapshot = self.db.unchecked_transaction()?;
        let overview = self.overview(since, client, true)?;
        let mut timelines = Vec::with_capacity(overview.sessions.len());
        for session in overview.sessions {
            let requests = self.requests(&session)?;
            let compactions = self.compactions(&session)?;
            timelines.push((session, requests, compactions));
        }
        snapshot.commit()?;
        Ok(timelines)
    }

    /// Whole-session input series and usage inside the selected period.
    fn input_series(
        &self,
        since: Option<i64>,
        until: i64,
        client: Option<Client>,
    ) -> Result<std::collections::HashMap<String, InputSeries>> {
        let mut stmt = self.db.prepare(
            "SELECT r.session, r.input, r.cached, r.at
               FROM requests r JOIN sessions s ON s.key = r.session
              WHERE (?1 IS NULL OR coalesce(s.ended, s.mtime * 1000) >= ?1)
                AND (?2 IS NULL OR s.client = ?2)
              ORDER BY r.session, r.offset",
        )?;
        let rows = stmt.query_map(params![since, client.map(Client::id)], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, Option<i64>>(2)?,
                row.get::<_, Option<i64>>(3)?,
            ))
        })?;
        let mut series = std::collections::HashMap::<String, InputSeries>::new();
        for row in rows {
            let (key, input, cached, at) = row?;
            let session = series.entry(key).or_default();
            session.inputs.push(input);
            if since.is_none_or(|cutoff| at.is_some_and(|at| (cutoff..=until).contains(&at))) {
                session.period_requests += 1;
                session.period_input += input;
                if let Some(cached) = cached {
                    session.period_cached += cached;
                    session.period_cache_input += input;
                }
            }
        }
        Ok(series)
    }

    /// Stored figures by session, as `(revision, numbers)`. The numbers are
    /// missing when the journal could not be read.
    pub fn facts(&self, table: Facts) -> Result<HashMap<String, (String, Option<String>)>> {
        let mut stmt = self.db.prepare(&format!(
            "SELECT session, revision, data FROM {}",
            table.name()
        ))?;
        let rows = stmt.query_map([], |row| Ok((row.get(0)?, (row.get(1)?, row.get(2)?))))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn save_facts(
        &mut self,
        table: Facts,
        facts: &[(String, String, Option<String>)],
    ) -> Result<()> {
        let tx = self.db.transaction()?;
        for (session, revision, data) in facts {
            // The session may have left the index during the read.
            tx.execute(
                &format!(
                    "INSERT OR REPLACE INTO {} (session, revision, data)
                     SELECT key, ?2, ?3 FROM sessions WHERE key = ?1",
                    table.name()
                ),
                params![session, revision, data],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn session_keys(&self) -> Result<Vec<String>> {
        let mut stmt = self.db.prepare("SELECT key FROM sessions")?;
        let rows = stmt.query_map([], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub(crate) fn refresh_session(&mut self, key: &str) -> Result<()> {
        let Some(prior) = checkpoint(&self.db, key)? else {
            return Ok(());
        };
        let path = PathBuf::from(&prior.path);
        let Ok(metadata) = std::fs::symlink_metadata(&path) else {
            return Ok(());
        };
        let Some((client, _)) = key.split_once(':') else {
            return Ok(());
        };
        let journal = Journal {
            client: Client::from_id(client),
            path,
            key: key.to_owned(),
            stamp: FileStamp::from_meta(&metadata),
        };
        if prior.is_current(&journal) || !metadata.is_file() {
            return Ok(());
        }
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let existing = checkpoint(&tx, key)?;
        if existing.is_some_and(|current| current.stamp == prior.stamp) {
            import(&tx, &journal)?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn timeline(&self, id: &str) -> Result<(Session, Vec<Request>, Vec<i64>)> {
        let snapshot = self.db.unchecked_transaction()?;
        let session = self.session(id)?;
        let requests = self.requests(&session)?;
        let compactions = self.compactions(&session)?;
        snapshot.commit()?;
        Ok((session, requests, compactions))
    }

    pub fn review_input(&self, start: i64, end: i64) -> Result<ReviewInput> {
        let snapshot = self.db.unchecked_transaction()?;
        let sessions = {
            let mut stmt = self.db.prepare(&format!(
                "SELECT {SESSION_COLUMNS}
                   FROM sessions s LEFT JOIN requests r ON r.session = s.key
                  WHERE EXISTS (
                      SELECT 1 FROM requests i WHERE i.session = s.key
                        AND i.at >= ?1 AND i.at < ?2
                        AND (i.input > 0 OR i.output > 0)
                  )
                  GROUP BY s.key ORDER BY s.key"
            ))?;
            stmt.query_map(params![start, end], read_session)?
                .collect::<rusqlite::Result<Vec<_>>>()?
        };
        let mut timelines = Vec::with_capacity(sessions.len());
        for session in sessions {
            let requests = self.requests(&session)?;
            let compactions = self.compactions(&session)?;
            timelines.push((session, requests, compactions));
        }
        let compactions = {
            let mut stmt = self.db.prepare(
                "SELECT s.client, count(*) FROM compactions c JOIN sessions s ON c.session = s.key
                  WHERE c.at >= ?1 AND c.at < ?2 GROUP BY s.client",
            )?;
            stmt.query_map(params![start, end], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()?
        };
        let undated_requests = self.db.query_row(
            "SELECT count(*) FROM requests WHERE at IS NULL",
            [],
            |row| row.get(0),
        )?;
        let empty_usage_samples = self.db.query_row(
            "SELECT count(*) FROM requests WHERE at >= ?1 AND at < ?2 AND input = 0 AND output = 0",
            params![start, end],
            |row| row.get(0),
        )?;
        let (baselines, unreadable_baselines) = self.read_baselines()?;
        snapshot.commit()?;
        Ok(ReviewInput {
            timelines,
            compactions,
            undated_requests,
            empty_usage_samples,
            baselines,
            unreadable_baselines,
        })
    }

    pub(crate) fn session(&self, id: &str) -> Result<Session> {
        let mut stmt = self.db.prepare(&format!(
            "SELECT {SESSION_COLUMNS}
               FROM sessions s LEFT JOIN requests r ON r.session = s.key
              WHERE s.key = ?1
                 OR substr(s.key, instr(s.key, ':') + 1) = ?1
                 OR (length(?1) >= 4 AND (
                       substr(s.key, -length(?1)) = ?1
                       OR substr(s.key, instr(s.key, ':') + 1, length(?1)) = ?1
                    ))
              GROUP BY s.key
              ORDER BY (s.key = ?1 OR substr(s.key, instr(s.key, ':') + 1) = ?1) DESC
              LIMIT 2"
        ))?;
        let mut found = stmt.query_map([id], read_session)?;
        let first = found
            .next()
            .transpose()?
            .ok_or_else(|| SessionLookupError::Missing(id.to_owned()))?;
        if first.key != id
            && let Some(second) = found.next().transpose()?
            && (first.native_id() != id || second.native_id() == id)
        {
            return Err(SessionLookupError::Ambiguous {
                id: id.to_owned(),
                example: first.key,
            }
            .into());
        }
        Ok(first)
    }

    fn requests(&self, session: &Session) -> Result<Vec<Request>> {
        let mut stmt = self.db.prepare(
            "SELECT offset, at, model, input, cached, output, sample FROM requests
             WHERE session = ?1 ORDER BY offset, sample",
        )?;
        let rows = stmt.query_map([&session.key], |row| {
            Ok(Request {
                sample: row.get(6)?,
                offset: row.get(0)?,
                at: row.get(1)?,
                model: row.get(2)?,
                usage: Usage {
                    input: row.get(3)?,
                    cached: row.get(4)?,
                    output: row.get(5)?,
                },
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    fn compactions(&self, session: &Session) -> Result<Vec<i64>> {
        let mut stmt = self
            .db
            .prepare("SELECT offset FROM compactions WHERE session = ?1 ORDER BY offset")?;
        let rows = stmt.query_map([&session.key], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

fn read_session(row: &Row<'_>) -> rusqlite::Result<Session> {
    Ok(Session {
        key: row.get(0)?,
        client: Client::from_id(&row.get::<_, String>(1)?),
        path: row.get::<_, String>(2)?.into(),
        stamp: FileStamp {
            dev: row.get(3)?,
            ino: row.get(4)?,
            size: row.get(5)?,
            mtime: row.get(6)?,
            mtime_ns: row.get(7)?,
            changed_at_ns: row.get(20)?,
        },
        offset: row.get(8)?,
        started: row.get(9)?,
        ended: row.get(10)?,
        last_request: row.get(19)?,
        cwd: row.get(11)?,
        model: row.get(12)?,
        bad_records: row.get(13)?,
        requests: row.get(14)?,
        peak: row.get(15)?,
        cached: row.get(16)?,
        input_with_cache_counts: row.get(17)?,
        compactions: row.get(18)?,
    })
}

fn checkpoint(db: &Connection, key: &str) -> rusqlite::Result<Option<Checkpoint>> {
    db.prepare_cached(
        "SELECT path, dev, ino, size, mtime, mtime_ns, changed_at_ns, reader
           FROM sessions WHERE key = ?1",
    )?
    .query_row([key], |row| {
        Ok(Checkpoint {
            path: row.get(0)?,
            stamp: FileStamp {
                dev: row.get(1)?,
                ino: row.get(2)?,
                size: row.get(3)?,
                mtime: row.get(4)?,
                mtime_ns: row.get(5)?,
                changed_at_ns: row.get(6)?,
            },
            reader: row.get(7)?,
        })
    })
    .optional()
}

fn import(db: &Connection, journal: &Journal) -> Result<()> {
    let path = utf8_path(&journal.path)?;
    let stamp = journal.stamp;
    // A journal can grow during an in-place rewrite. Rebuild the changed
    // journal so the indexed counters describe the same bytes as its evidence.
    db.execute("DELETE FROM sessions WHERE key = ?1", [&journal.key])?;
    db.execute(
        "INSERT INTO sessions
             (key, client, path, dev, ino, size, mtime, mtime_ns, changed_at_ns, reader)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            journal.key,
            journal.client.id(),
            path,
            stamp.dev,
            stamp.ino,
            stamp.size,
            stamp.mtime,
            stamp.mtime_ns,
            stamp.changed_at_ns,
            journal.client.reader(),
        ],
    )?;

    let mut started: Option<i64> = None;
    let mut ended: Option<i64> = None;
    let mut cwd = match journal.client {
        Client::Kimi => providers::kimi_metadata(&journal.path).and_then(|state| state.cwd),
        Client::Gemini => journal::gemini::project_root(&journal.path),
        _ => None,
    };
    let mut model: Option<String> = None;
    let mut put_request = db.prepare_cached(
        "INSERT INTO requests (session, sample, offset, at, model, input, cached, output)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT(session, sample) DO UPDATE SET input = excluded.input,
             cached = excluded.cached, output = excluded.output,
             model = CASE WHEN ?9 THEN excluded.model ELSE requests.model END
         WHERE ?9 OR (excluded.input + excluded.output >= requests.input + requests.output
           AND (excluded.input <> requests.input OR excluded.output <> requests.output
                OR excluded.cached IS NOT requests.cached))",
    )?;
    let mut put_compaction = db.prepare_cached(
        "INSERT INTO compactions (session, offset, kind, at)
         SELECT ?1, ?2, ?3, ?4 WHERE NOT EXISTS (
            SELECT 1 FROM compactions c
            WHERE c.session = ?1 AND c.offset = (
              SELECT max(offset) FROM compactions WHERE session = ?1
            )
            AND c.kind = 'compacted' AND ?3 = 'context_compacted'
            AND (c.at IS NULL OR ?4 IS NULL OR abs(c.at - ?4) <= 2000)
            AND NOT EXISTS (SELECT 1 FROM requests r
                WHERE r.session = ?1 AND r.offset > c.offset)
         )",
    )?;
    let events = journal::events(journal, |offset, at, event| {
        if let Some(at) = at {
            started = Some(started.map_or(at, |start| start.min(at)));
            ended = Some(ended.map_or(at, |end| end.max(at)));
        }
        if cwd.is_none() {
            cwd = event.cwd.map(std::borrow::Cow::into_owned);
        }
        if let Some(observed) = event.model
            && model.as_deref() != Some(observed)
        {
            model = Some(observed.to_owned());
        }
        if let Some((key, usage)) = event.request {
            // A repeated completed planner step revises its counters in place,
            // including downward corrections. Retain the first position in the timeline.
            let revised_step = journal.client == Client::Antigravity;
            let request_model = if revised_step || journal.client == Client::Gemini {
                event.model
            } else {
                model.as_deref()
            };
            put_request.execute(params![
                journal.key,
                key,
                offset,
                at,
                request_model,
                usage.input,
                usage.cached,
                usage.output,
                revised_step,
            ])?;
        }
        if let Some(kind) = event.compaction {
            put_compaction.execute(params![journal.key, offset, kind, at])?;
        }
        Ok(())
    });
    let (new_offset, bad_records) = events.context("index a local journal")?;
    db.execute(
        "UPDATE sessions SET offset = ?2, started = ?3, ended = ?4, cwd = ?5, model = ?6,
                bad_records = ?7 WHERE key = ?1",
        params![
            journal.key,
            new_offset,
            started,
            ended,
            cwd,
            model,
            bad_records
        ],
    )?;
    Ok(())
}

fn utf8_path(path: &Path) -> Result<&str> {
    path.to_str().context("journal path is not valid UTF-8")
}
