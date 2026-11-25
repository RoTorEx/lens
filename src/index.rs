use std::collections::HashSet;
use std::fs::{DirBuilder, OpenOptions};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use rusqlite::{Connection, OptionalExtension, Row, TransactionBehavior, params};

use crate::journal::{self, Client, Discovery, FileStamp, Frame, Journal, Usage};
use crate::startup::{Baseline, Snapshot};

const SCHEMA: &str = "
CREATE TABLE sessions (
    key TEXT PRIMARY KEY,
    client TEXT NOT NULL CHECK (client IN ('codex', 'claude')),
    path TEXT NOT NULL,
    dev INTEGER NOT NULL,
    ino INTEGER NOT NULL,
    size INTEGER NOT NULL,
    mtime INTEGER NOT NULL,
    mtime_ns INTEGER NOT NULL,
    offset INTEGER NOT NULL DEFAULT 0,
    started INTEGER,
    ended INTEGER,
    cwd TEXT,
    model TEXT,
    bad_records INTEGER NOT NULL DEFAULT 0
);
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
) WITHOUT ROWID;
PRAGMA user_version = 1;";

const STARTUP_SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS startup_baselines (
    id INTEGER PRIMARY KEY,
    snapshot TEXT NOT NULL
);";

pub struct Index {
    db: Connection,
}

pub struct Refresh {
    pub unreadable: usize,
}

pub struct Overview {
    pub sessions: Vec<Session>,
    pub empty: usize,
    pub bad_records: i64,
}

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

pub struct Request {
    pub offset: i64,
    pub at: Option<i64>,
    pub model: Option<String>,
    pub usage: Usage,
}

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
    offset: i64,
    started: Option<i64>,
    ended: Option<i64>,
    cwd: Option<String>,
    model: Option<String>,
    bad_records: i64,
}

const SESSION_COLUMNS: &str = "
    s.key, s.client, s.path, s.dev, s.ino, s.size, s.mtime, s.mtime_ns, s.offset,
    s.started, s.ended, s.cwd, s.model, s.bad_records,
    count(r.sample), max(r.input), coalesce(sum(r.cached), 0),
    coalesce(sum(CASE WHEN r.cached IS NOT NULL THEN r.input END), 0),
    (SELECT count(*) FROM compactions c WHERE c.session = s.key), max(r.at)";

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

impl Index {
    pub fn open(path: &Path) -> Result<Self> {
        let mut db = open_local(path)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        match tx.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))? {
            0 => tx.execute_batch(SCHEMA)?,
            1 => {}
            version => bail!("unsupported Lens index version {version}"),
        }
        tx.execute_batch(STARTUP_SCHEMA)?;
        tx.commit()?;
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

    pub fn baselines(&self) -> Result<Vec<Baseline>> {
        Ok(self.read_baselines(false)?.0)
    }

    fn read_baselines(&self, keep_readable: bool) -> Result<(Vec<Baseline>, usize)> {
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
                Err(_) if keep_readable => unreadable += 1,
                Err(error) => return Err(error),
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
                && old.stamp == journal.stamp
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
            match import(&savepoint, journal, existing) {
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
        let stamp = FileStamp::from_meta(&metadata);
        if stamp == prior.stamp || !metadata.is_file() || !stamp.same_file(prior.stamp) {
            return Ok(());
        }
        let Some((client, _)) = key.split_once(':') else {
            return Ok(());
        };
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let existing = checkpoint(&tx, key)?;
        if let Some(existing) = existing.filter(|current| current.stamp == prior.stamp) {
            let journal = Journal {
                client: Client::from_id(client),
                path,
                key: key.to_owned(),
                stamp,
            };
            import(&tx, &journal, Some(existing))?;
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
        let (baselines, unreadable_baselines) = self.read_baselines(true)?;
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

    fn session(&self, id: &str) -> Result<Session> {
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
            .with_context(|| format!("session {id:?} was not found"))?;
        if first.key != id
            && let Some(second) = found.next().transpose()?
        {
            ensure!(
                first.native_id() == id && second.native_id() != id,
                "session ID {id:?} is ambiguous; use the full ID (for example {})",
                first.key
            );
        }
        Ok(first)
    }

    fn requests(&self, session: &Session) -> Result<Vec<Request>> {
        let mut stmt = self.db.prepare(
            "SELECT offset, at, model, input, cached, output FROM requests
             WHERE session = ?1 ORDER BY offset, sample",
        )?;
        let rows = stmt.query_map([&session.key], |row| {
            Ok(Request {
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
        "SELECT path, dev, ino, size, mtime, mtime_ns, offset, started, ended, cwd, model,
                bad_records FROM sessions WHERE key = ?1",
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
            },
            offset: row.get(6)?,
            started: row.get(7)?,
            ended: row.get(8)?,
            cwd: row.get(9)?,
            model: row.get(10)?,
            bad_records: row.get(11)?,
        })
    })
    .optional()
}

fn import(db: &Connection, journal: &Journal, existing: Option<Checkpoint>) -> Result<()> {
    let path = utf8_path(&journal.path)?;
    let stamp = journal.stamp;

    let mut state = match existing {
        Some(old) if stamp.same_file(old.stamp) && stamp.size > old.stamp.size => old,
        _ => {
            db.execute("DELETE FROM sessions WHERE key = ?1", [&journal.key])?;
            db.execute(
                "INSERT INTO sessions (key, client, path, dev, ino, size, mtime, mtime_ns)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    journal.key,
                    journal.client.id(),
                    path,
                    stamp.dev,
                    stamp.ino,
                    stamp.size,
                    stamp.mtime,
                    stamp.mtime_ns,
                ],
            )?;
            Checkpoint {
                path: path.to_owned(),
                stamp,
                offset: 0,
                started: None,
                ended: None,
                cwd: None,
                model: None,
                bad_records: 0,
            }
        }
    };

    let mut put_request = db.prepare_cached(
        "INSERT INTO requests (session, sample, offset, at, model, input, cached, output)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT(session, sample) DO UPDATE SET input = excluded.input,
             cached = excluded.cached, output = excluded.output
         WHERE excluded.input + excluded.output >= requests.input + requests.output
           AND (excluded.input <> requests.input OR excluded.output <> requests.output
                OR excluded.cached IS NOT requests.cached)",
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
    let new_offset = journal::scan(
        &journal.path,
        stamp,
        state.offset,
        stamp.size,
        |offset, line| {
            let Ok(frame) = Frame::read(line) else {
                state.bad_records += 1;
                return Ok(());
            };
            if frame.sidechain {
                return Ok(());
            }
            let at = frame.time();
            if let Some(at) = at {
                state.started = Some(state.started.map_or(at, |start| start.min(at)));
                state.ended = Some(state.ended.map_or(at, |end| end.max(at)));
            }
            let Ok(event) = frame.indexing(journal.client, offset) else {
                state.bad_records += 1;
                return Ok(());
            };
            if state.cwd.is_none() {
                state.cwd = event.cwd.map(std::borrow::Cow::into_owned);
            }
            if let Some(model) = event.model
                && state.model.as_deref() != Some(model)
            {
                state.model = Some(model.to_owned());
            }
            if let Some((key, usage)) = event.request {
                put_request.execute(params![
                    journal.key,
                    key,
                    offset,
                    at,
                    state.model,
                    usage.input,
                    usage.cached,
                    usage.output,
                ])?;
            }
            if let Some(kind) = event.compaction {
                put_compaction.execute(params![journal.key, offset, kind, at])?;
            }
            Ok(())
        },
    );
    let new_offset = new_offset.context("index a local journal")?;
    db.execute(
        "UPDATE sessions SET path = ?2, dev = ?3, ino = ?4, size = ?5, mtime = ?6, mtime_ns = ?7,
                offset = ?8, started = ?9, ended = ?10, cwd = ?11, model = ?12, bad_records = ?13
         WHERE key = ?1",
        params![
            journal.key,
            path,
            stamp.dev,
            stamp.ino,
            stamp.size,
            stamp.mtime,
            stamp.mtime_ns,
            new_offset,
            state.started,
            state.ended,
            state.cwd,
            state.model,
            state.bad_records,
        ],
    )?;
    Ok(())
}

fn utf8_path(path: &Path) -> Result<&str> {
    path.to_str().context("journal path is not valid UTF-8")
}
