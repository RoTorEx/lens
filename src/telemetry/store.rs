use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use rusqlite::{Connection, OpenFlags, OptionalExtension, Row, TransactionBehavior, params};

use super::approval::{Approval, Resolution};
use super::otlp::{Batch, Signal};
use super::{Event, Run, now};
use crate::index::{check_foreign_keys, open_local};
use crate::journal::Client;

const RUN_FIELDS: &str = "
    id INTEGER PRIMARY KEY,
    client TEXT NOT NULL CHECK (client IN ('codex', 'claude', 'qwen', 'kimi')),
    version TEXT,
    harness TEXT,
    kernel TEXT,
    native_session TEXT,
    started INTEGER NOT NULL,
    heartbeat INTEGER NOT NULL,
    elapsed INTEGER,
    exit_code INTEGER,
    capture INTEGER NOT NULL,
    logs INTEGER NOT NULL DEFAULT 0,
    spans INTEGER NOT NULL DEFAULT 0,
    rejected INTEGER NOT NULL DEFAULT 0";

const SCHEMA: &str = "
CREATE INDEX IF NOT EXISTS time_run_session ON time_runs (client, native_session);
CREATE TABLE IF NOT EXISTS time_events (
    run INTEGER NOT NULL REFERENCES time_runs(id) ON DELETE CASCADE,
    session TEXT NOT NULL,
    fingerprint TEXT NOT NULL,
    at INTEGER NOT NULL,
    event TEXT NOT NULL,
    PRIMARY KEY (run, fingerprint)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS time_event_session ON time_events (session, run, at);
CREATE TABLE IF NOT EXISTS time_approval_streams (
    run INTEGER PRIMARY KEY REFERENCES time_runs(id) ON DELETE CASCADE
);
CREATE TABLE IF NOT EXISTS time_stream_sessions (
    run INTEGER NOT NULL REFERENCES time_approval_streams(run) ON DELETE CASCADE,
    session TEXT NOT NULL,
    PRIMARY KEY (run, session)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS time_stream_session ON time_stream_sessions (session, run);
CREATE TABLE IF NOT EXISTS time_approvals (
    id INTEGER PRIMARY KEY,
    run INTEGER NOT NULL REFERENCES time_runs(id) ON DELETE CASCADE,
    request TEXT NOT NULL,
    session TEXT NOT NULL,
    started INTEGER NOT NULL,
    native_start INTEGER NOT NULL,
    ended INTEGER,
    resolution TEXT
);
CREATE UNIQUE INDEX IF NOT EXISTS time_approval_pending
    ON time_approvals (run, request) WHERE ended IS NULL;
CREATE INDEX IF NOT EXISTS time_approval_request ON time_approvals (run, request);
CREATE INDEX IF NOT EXISTS time_approval_session ON time_approvals (session, run);";

const RUN_COLUMNS: &str = "r.id, r.client, r.version, r.harness, r.kernel, r.started,
    r.heartbeat, r.elapsed, r.exit_code, r.capture, r.logs, r.spans, r.rejected,
    (SELECT count(*) FROM (
        SELECT session FROM time_events WHERE run = r.id
        UNION SELECT session FROM time_stream_sessions WHERE run = r.id
        UNION SELECT session FROM time_approvals WHERE run = r.id
        UNION SELECT r.native_session WHERE r.native_session IS NOT NULL
    )), (SELECT count(*) FROM time_events WHERE run = r.id),
    EXISTS (SELECT 1 FROM time_approval_streams WHERE run = r.id),
    (SELECT count(*) FROM time_approvals WHERE run = r.id AND ended IS NULL)";

const APPROVAL_COLUMNS: &str = "a.run, a.session, a.started, a.native_start, a.ended, a.resolution";
const SESSION_LINKS: &str = "
    SELECT id AS run, native_session AS session FROM time_runs WHERE native_session IS NOT NULL
    UNION SELECT run, session FROM time_events
    UNION SELECT run, session FROM time_stream_sessions
    UNION SELECT run, session FROM time_approvals";
const WRITE_TIMEOUT: Duration = Duration::from_secs(2);

pub(super) struct Store {
    db: Connection,
}

impl Store {
    pub(super) fn open(index_path: &Path) -> Result<Self> {
        // Journal refresh takes a write lock while reading new records. Keep
        // capture on a different database so opening Lens cannot stall OTLP.
        let mut db = open_local(&timing_path(index_path))?;
        db.busy_timeout(WRITE_TIMEOUT)?;
        db.pragma_update(None, "foreign_keys", false)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        match tx.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))? {
            0 => {
                let legacy: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'time_runs')",
                    [],
                    |row| row.get(0),
                )?;
                if legacy {
                    tx.execute_batch(&format!("CREATE TABLE time_runs_new ({RUN_FIELDS});"))?;
                    tx.execute_batch(
                        "INSERT INTO time_runs_new SELECT * FROM time_runs;
                         DROP TABLE time_runs;
                         ALTER TABLE time_runs_new RENAME TO time_runs;",
                    )?;
                    check_foreign_keys(&tx)?;
                } else {
                    tx.execute_batch(&format!("CREATE TABLE time_runs ({RUN_FIELDS});"))?;
                }
                tx.execute_batch(SCHEMA)?;
                tx.pragma_update(None, "user_version", 1)?;
            }
            1 => {}
            version => bail!("unsupported Lens recording database version {version}"),
        }
        tx.commit()?;
        db.pragma_update(None, "foreign_keys", true)?;
        Ok(Self { db })
    }

    pub(super) fn existing(index_path: &Path) -> Result<Option<Self>> {
        let path = timing_path(index_path);
        if !path.try_exists()? {
            return Ok(None);
        }
        let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        db.busy_timeout(WRITE_TIMEOUT)?;
        // The initial timing database predates approval streams. Supply empty
        // connection-local tables for that schema without modifying the file.
        let approval_tables: i64 = db.query_row(
            "SELECT count(*) FROM sqlite_master WHERE type = 'table'
             AND name IN ('time_approval_streams', 'time_stream_sessions', 'time_approvals')",
            [],
            |row| row.get(0),
        )?;
        if approval_tables == 0 {
            db.execute_batch(
                "CREATE TEMP TABLE time_approval_streams (run INTEGER);
                 CREATE TEMP TABLE time_stream_sessions (run INTEGER, session TEXT);
                 CREATE TEMP TABLE time_approvals (
                     id INTEGER, run INTEGER, session TEXT, started INTEGER,
                     native_start INTEGER, ended INTEGER, resolution TEXT
                 );",
            )?;
        }
        Ok(Some(Self { db }))
    }

    pub(super) fn snapshot(&self) -> Result<rusqlite::Transaction<'_>> {
        Ok(self.db.unchecked_transaction()?)
    }

    pub(super) fn start_recording(
        &self,
        client: Client,
        version: Option<&str>,
        harness: Option<&str>,
        kernel: Option<&str>,
        native_session: Option<&str>,
        capture: bool,
    ) -> Result<i64> {
        self.db.execute(
            "INSERT INTO time_runs (client, version, harness, kernel, native_session, capture, started, heartbeat)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
            params![client.id(), version, harness, kernel, native_session, capture, now()],
        )?;
        Ok(self.db.last_insert_rowid())
    }

    pub(super) fn recording_heartbeat(&self, id: i64) -> Result<()> {
        // The child supervisor must keep polling for exit while storage is busy.
        self.db.busy_timeout(Duration::ZERO)?;
        let updated = self.db.execute(
            "UPDATE time_runs SET heartbeat = ?2 WHERE id = ?1 AND elapsed IS NULL",
            params![id, now()],
        );
        self.db.busy_timeout(WRITE_TIMEOUT)?;
        updated?;
        Ok(())
    }

    pub(super) fn discard_unstarted_recording(&self, id: i64) -> Result<()> {
        self.db
            .execute("DELETE FROM time_runs WHERE id = ?1", [id])?;
        Ok(())
    }

    pub(super) fn finish_recording(
        &self,
        id: i64,
        elapsed: i64,
        exit_code: i64,
        ended_at: i64,
    ) -> Result<()> {
        let tx = self.db.unchecked_transaction()?;
        tx.execute(
            "UPDATE time_runs SET elapsed = ?2, exit_code = ?3 WHERE id = ?1",
            params![id, elapsed, exit_code],
        )?;
        tx.execute(
            "UPDATE time_approvals SET ended = max(started, ?2), resolution = ?3
             WHERE run = ?1 AND (ended IS NULL OR ended > ?2)",
            params![id, ended_at, Resolution::Ended.key()],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub(super) fn enable_approval_stream(&self, id: i64) -> Result<()> {
        self.db
            .execute("INSERT INTO time_approval_streams (run) VALUES (?1)", [id])?;
        Ok(())
    }

    pub(super) fn link_stream_session(&self, run: i64, session: &str) -> Result<()> {
        self.db.execute(
            "INSERT INTO time_stream_sessions (run, session)
             SELECT ?1, ?2 WHERE EXISTS (SELECT 1 FROM time_runs WHERE id = ?1 AND elapsed IS NULL)
             ON CONFLICT DO NOTHING",
            params![run, session],
        )?;
        Ok(())
    }

    pub(super) fn start_approval(
        &self,
        run: i64,
        request: &str,
        session: &str,
        started: i64,
        native_start: bool,
    ) -> Result<()> {
        self.db.execute(
            "INSERT INTO time_approvals (run, request, session, started, native_start)
             SELECT ?1, ?2, ?3, ?4, ?5
             WHERE EXISTS (SELECT 1 FROM time_runs WHERE id = ?1 AND elapsed IS NULL)
             ON CONFLICT DO NOTHING",
            params![run, request, session, started, native_start],
        )?;
        Ok(())
    }

    pub(super) fn resolve_approval(
        &self,
        run: i64,
        request: &str,
        resolution: Resolution,
        at: i64,
    ) -> Result<()> {
        self.db.execute(
            "UPDATE time_approvals SET ended = ?3, resolution = ?4
             WHERE id = (
                 SELECT max(id) FROM time_approvals WHERE run = ?1 AND request = ?2 AND started <= ?3
             ) AND (ended IS NULL OR (resolution = ?5 AND ?6 AND ?3 <= ended))",
            params![
                run,
                request,
                at,
                resolution.key(),
                Resolution::Resolved.key(),
                resolution.host_replied()
            ],
        )?;
        Ok(())
    }

    pub(super) fn reject_batch(&self, id: i64) -> Result<()> {
        self.db.execute(
            "UPDATE time_runs SET rejected = rejected + 1 WHERE id = ?1",
            [id],
        )?;
        Ok(())
    }

    pub(super) fn save_batch(&mut self, id: i64, signal: Signal, batch: Batch) -> Result<()> {
        let tx = self.db.transaction()?;
        {
            let mut insert = tx.prepare_cached(
                "INSERT INTO time_events (run, session, fingerprint, at, event)
                 VALUES (?1, ?2, ?3, ?4, ?5) ON CONFLICT DO NOTHING",
            )?;
            for (fingerprint, event) in batch.events {
                let json = serde_json::to_string(&event)?;
                insert.execute(params![id, event.session, fingerprint, event.at, json])?;
            }
        }
        let field = match signal {
            Signal::Logs => "logs",
            Signal::Traces => "spans",
        };
        tx.execute(
            &format!("UPDATE time_runs SET {field} = 1 WHERE id = ?1"),
            [id],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub(super) fn recent_recordings(&self) -> Result<Vec<Run>> {
        let mut stmt = self.db.prepare(&format!(
            "SELECT {RUN_COLUMNS} FROM time_runs r ORDER BY r.id DESC LIMIT 30"
        ))?;
        let rows = stmt.query_map([], read_run)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub(super) fn recordings_started_in(&self, start: i64, end: i64) -> Result<Vec<Run>> {
        let mut stmt = self.db.prepare(&format!(
            "SELECT {RUN_COLUMNS} FROM time_runs r
              WHERE r.started >= ?1 AND r.started < ?2 ORDER BY r.started, r.id"
        ))?;
        let rows = stmt.query_map(params![start, end], read_run)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub(super) fn recording(&self, id: i64) -> Result<Run> {
        self.db
            .query_row(
                &format!("SELECT {RUN_COLUMNS} FROM time_runs r WHERE r.id = ?1"),
                [id],
                read_run,
            )
            .optional()?
            .with_context(|| format!("recording #{id} was not found"))
    }

    pub(super) fn session_recordings(&self, client: Client, session: &str) -> Result<Vec<Run>> {
        let mut stmt = self.db.prepare(&format!(
            "SELECT {RUN_COLUMNS} FROM time_runs r
             WHERE r.client = ?1 AND r.id IN (
                 SELECT run FROM ({SESSION_LINKS}) WHERE session = ?2
             )
             ORDER BY r.id"
        ))?;
        let rows = stmt.query_map(params![client.id(), session], read_run)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub(super) fn recording_sessions(&self, id: i64) -> Result<Vec<String>> {
        let mut stmt = self.db.prepare(&format!(
            "SELECT session FROM ({SESSION_LINKS}) WHERE run = ?1 ORDER BY 1"
        ))?;
        let rows = stmt.query_map([id], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Recorded launches that carry a Harness label: each linked session
    /// key with the label and launch time, ordered by launch.
    pub(super) fn harness_links(&self) -> Result<Vec<(String, String, i64)>> {
        let mut stmt = self.db.prepare(&format!(
            "SELECT r.client, links.session, r.harness, r.started
               FROM ({SESSION_LINKS}) links JOIN time_runs r ON r.id = links.run
              WHERE r.harness IS NOT NULL AND r.harness <> ''
              ORDER BY r.started, r.id"
        ))?;
        let rows = stmt.query_map([], |row| {
            let client = row.get::<_, String>(0)?;
            let id = row.get::<_, String>(1)?;
            Ok((format!("{client}:{id}"), row.get(2)?, row.get(3)?))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Each Harness label with its first recorded launch and launch count.
    pub(super) fn harness_launches(&self) -> Result<Vec<(String, i64, i64)>> {
        let mut stmt = self.db.prepare(
            "SELECT harness, min(started), count(*) FROM time_runs
              WHERE harness IS NOT NULL AND harness <> ''
              GROUP BY harness ORDER BY min(started), harness",
        )?;
        let rows = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub(super) fn recorded_session_keys(&self) -> Result<HashSet<String>> {
        let mut stmt = self.db.prepare(&format!(
            "SELECT r.client, links.session FROM ({SESSION_LINKS}) links JOIN time_runs r ON r.id = links.run"
        ))?;
        let rows = stmt.query_map([], |row| {
            let client = row.get::<_, String>(0)?;
            let id = row.get::<_, String>(1)?;
            Ok(format!("{client}:{id}"))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub(super) fn session_recording_events(
        &self,
        client: Client,
        session: &str,
    ) -> Result<Vec<Event>> {
        let mut stmt = self.db.prepare(
            "SELECT e.run, e.event FROM time_events e JOIN time_runs r ON r.id = e.run
             WHERE e.session = ?1 AND r.client = ?2 ORDER BY e.at, e.run, e.fingerprint",
        )?;
        let json = stmt.query_map(params![session, client.id()], read_stored)?;
        read_events(json)
    }

    pub(super) fn recording_events(&self, id: i64) -> Result<Vec<Event>> {
        let mut stmt = self.db.prepare(
            "SELECT run, event FROM time_events WHERE run = ?1 ORDER BY at, fingerprint",
        )?;
        let json = stmt.query_map([id], read_stored)?;
        read_events(json)
    }

    pub(super) fn recording_approvals(&self, id: i64) -> Result<Vec<Approval>> {
        let mut stmt = self.db.prepare(&format!(
            "SELECT {APPROVAL_COLUMNS} FROM time_approvals a WHERE a.run = ?1 ORDER BY a.started, a.id"
        ))?;
        let rows = stmt.query_map([id], read_approval)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub(super) fn session_approvals(&self, client: Client, session: &str) -> Result<Vec<Approval>> {
        let mut stmt = self.db.prepare(&format!(
            "SELECT {APPROVAL_COLUMNS} FROM time_approvals a JOIN time_runs r ON r.id = a.run
             WHERE r.client = ?1 AND a.session = ?2 ORDER BY a.started, a.id"
        ))?;
        let rows = stmt.query_map(params![client.id(), session], read_approval)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub(super) fn session_has_approval_stream(
        &self,
        client: Client,
        session: &str,
    ) -> Result<bool> {
        Ok(self.db.query_row(
            "SELECT EXISTS (
                SELECT 1 FROM time_stream_sessions s JOIN time_runs r ON r.id = s.run
                WHERE r.client = ?1 AND s.session = ?2
            )",
            params![client.id(), session],
            |row| row.get(0),
        )?)
    }
}

fn timing_path(index_path: &Path) -> PathBuf {
    let mut path = index_path.as_os_str().to_owned();
    path.push(".time");
    path.into()
}

fn read_approval(row: &Row<'_>) -> rusqlite::Result<Approval> {
    let resolution: Option<String> = row.get(5)?;
    Ok(Approval {
        run: row.get(0)?,
        session: row.get(1)?,
        start: row.get(2)?,
        native_start: row.get(3)?,
        end: row.get(4)?,
        resolution: resolution.as_deref().map(Resolution::parse),
    })
}

fn read_stored(row: &Row<'_>) -> rusqlite::Result<(i64, String)> {
    Ok((row.get(0)?, row.get(1)?))
}

fn read_events(rows: impl Iterator<Item = rusqlite::Result<(i64, String)>>) -> Result<Vec<Event>> {
    rows.map(|item| {
        let (run, json) = item?;
        let mut event: Event = serde_json::from_str(&json)?;
        event.recording = Some(run);
        Ok(event)
    })
    .collect()
}

fn read_run(row: &Row<'_>) -> rusqlite::Result<Run> {
    Ok(Run {
        id: row.get(0)?,
        client: Client::from_id(row.get_ref(1)?.as_str()?),
        version: row.get(2)?,
        harness: row.get(3)?,
        kernel: row.get(4)?,
        started: row.get(5)?,
        heartbeat: row.get(6)?,
        elapsed: row.get(7)?,
        exit_code: row.get(8)?,
        capture: row.get(9)?,
        logs: row.get(10)?,
        spans: row.get(11)?,
        rejected: row.get(12)?,
        sessions: row.get(13)?,
        events: row.get(14)?,
        approval_stream: row.get(15)?,
        pending_approvals: row.get(16)?,
    })
}
