use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::Path;

use anyhow::Result;
use serde::Deserialize;
use serde_json::{Value, json};

use super::approval::Approval;
use super::harness::HookLog;
use super::store::Store;
use super::{
    Event, Kind, Origin, Outcome, Run, identifier, native_id, now, question_tool, reconcile_events,
    union_ms,
};
use crate::detail::{self, ToolMark};
use crate::index::{Index, Request, Session};
use crate::journal::{self, Client, Frame, providers};
use crate::local;

pub(crate) const SESSION_TIMELINE: &str = "Session timeline";

fn run_state(run: &Run, pending: bool) -> &'static str {
    match run.exit_code {
        Some(0) => "Finished",
        Some(_) => "Exited with error",
        None if run.live() && pending => "Waiting for approval",
        None if run.live() => "Client open",
        None => "No heartbeat",
    }
}

pub(crate) enum Row {
    Section(&'static str),
    Fact(&'static str, String),
    Note(String),
    Activity(Activity),
    Session(String, String),
}

pub(crate) struct Activity {
    pub offset: String,
    pub lane: &'static str,
    pub label: String,
    pub measurement: String,
    pub failed: bool,
    pub start: u16,
    pub end: u16,
    pub ranged: bool,
}

pub(crate) struct Report {
    pub heading: String,
    pub rows: Vec<Row>,
    pub live_approvals: bool,
}

pub fn show_run(out: impl Write, path: &Path, id: Option<i64>) -> Result<()> {
    match id {
        Some(id) => show(out, recording_report(path, id)?),
        None => show_recent(out, recent_recordings(path)?),
    }
}

pub(crate) fn recording_report(path: &Path, id: i64) -> Result<Report> {
    let store =
        Store::existing(path)?.ok_or_else(|| anyhow::anyhow!("recording #{id} was not found"))?;
    let snapshot = store.snapshot()?;
    let run = store.recording(id)?;
    let ids = store.recording_sessions(id)?;
    let mut events = store.recording_events(id)?;
    let approvals = store.recording_approvals(id)?;
    snapshot.commit()?;
    reconcile_events(&mut events);
    let mut report = report(
        run.client,
        None,
        std::slice::from_ref(&run),
        &events,
        &ids,
        &approvals,
    );
    for id in ids {
        report.rows.push(Row::Session(
            format!("{}:{id}", run.client.id()),
            crate::label(&id, 70),
        ));
    }
    Ok(report)
}

pub fn show_session(out: impl Write, index: &Index, home: &Path, id: &str) -> Result<()> {
    let (session, requests, compactions) = index.timeline(id)?;
    show(
        out,
        session_report_for(index.path()?, home, &session, &requests, &compactions)?,
    )
}

fn show(mut out: impl Write, report: Report) -> Result<()> {
    writeln!(out, "{}", report.heading)?;
    for row in report.rows {
        match row {
            Row::Section(name) => writeln!(out, "\n{name}")?,
            Row::Fact(label, value) => writeln!(out, "  {label:<19} {value}")?,
            Row::Note(note) => writeln!(out, "  {note}")?,
            Row::Activity(event) => writeln!(
                out,
                "  {:>9}  {:<12}  {}{}",
                event.offset, event.lane, event.label, event.measurement
            )?,
            Row::Session(..) => {}
        }
    }
    Ok(())
}

pub(crate) struct Recording {
    pub id: i64,
    pub client: Client,
    pub started: i64,
    pub sessions: i64,
    pub status: &'static str,
    pub source: &'static str,
    pub approval_stream: bool,
}

pub(crate) fn recent_recordings(path: &Path) -> Result<Vec<Recording>> {
    let Some(store) = Store::existing(path)? else {
        return Ok(Vec::new());
    };
    Ok(store
        .recent_recordings()?
        .into_iter()
        .map(|run| Recording {
            id: run.id,
            client: run.client,
            started: run.started,
            sessions: run.sessions,
            status: run_state(&run, run.pending_approvals > 0),
            source: run_source(&run),
            approval_stream: run.approval_stream,
        })
        .collect())
}

fn show_recent(mut out: impl Write, runs: Vec<Recording>) -> Result<()> {
    if runs.is_empty() {
        writeln!(
            out,
            "No Lens recordings. Start with lens -- codex, lens -- claude, lens -- qwen or lens -- kimi."
        )?;
        return Ok(());
    }
    writeln!(
        out,
        "{:<6} {:<13} {:<16} {:<8} SOURCE",
        "RUN", "CLIENT", "STARTED", "SESSIONS"
    )?;
    for run in runs {
        writeln!(
            out,
            "#{:<5} {:<13} {:<16} {:<8} {} · {}{}",
            run.id,
            run.client.name(),
            local(Some(run.started), "%m-%d %H:%M:%S"),
            run.sessions,
            run.status,
            run.source,
            if run.approval_stream {
                " · host approval stream"
            } else {
                ""
            },
        )?;
    }
    writeln!(
        out,
        "\nUse lens time --run RUN with the same --db option, if supplied."
    )?;
    Ok(())
}

fn run_source(run: &Run) -> &'static str {
    if !run.capture {
        return "Journal timing";
    }
    if run.received() && run.events == 0 {
        return "OTLP received · no timing events";
    }
    match (run.logs, run.spans, run.live()) {
        (true, true, _) => "OTLP logs + traces",
        (true, false, _) => "OTLP logs",
        (false, true, _) => "OTLP traces",
        (false, false, true) => "Waiting for local OTLP",
        (false, false, false) => "No local OTLP received",
    }
}

pub(crate) fn session_report_for(
    path: &Path,
    home: &Path,
    session: &Session,
    requests: &[Request],
    compactions: &[i64],
) -> Result<Report> {
    let id = native_id(session.native_id()).unwrap_or_else(|| session.native_id().to_owned());
    let capture = SessionCapture::read(path, session.client, &id);
    let recording_unavailable = capture.is_err();
    let capture = capture.unwrap_or_default();
    let journal = journal_events(session, &id, requests, compactions);
    let hooks = HookLog::read(home, session.client, session.native_id());
    let mut report = report(
        session.client,
        Some(SessionEvidence {
            session,
            journal: journal.as_deref().ok(),
            hooks: &hooks,
            approval_stream: capture.approval_stream || !capture.approvals.is_empty(),
            recording_unavailable,
        }),
        &capture.runs,
        &capture.events,
        &[],
        &capture.approvals,
    );
    if journal.is_err() {
        report.rows.insert(
            1,
            Row::Note("Journal moved or could not be read. Refresh the session list.".into()),
        );
    }
    Ok(report)
}

#[derive(Default)]
struct SessionCapture {
    runs: Vec<Run>,
    events: Vec<Event>,
    approvals: Vec<Approval>,
    approval_stream: bool,
}

impl SessionCapture {
    fn read(path: &Path, client: Client, id: &str) -> Result<Self> {
        let Some(store) = Store::existing(path)? else {
            return Ok(Self::default());
        };
        let snapshot = store.snapshot()?;
        let mut capture = Self {
            runs: store.session_recordings(client, id)?,
            events: store.session_recording_events(client, id)?,
            approvals: store.session_approvals(client, id)?,
            approval_stream: store.session_has_approval_stream(client, id)?,
        };
        snapshot.commit()?;
        reconcile_events(&mut capture.events);
        Ok(capture)
    }
}

/// The same session evidence as Time, with timestamps and coverage instead
/// of preformatted rows. Only observation metadata leaves the timing reader.
pub(crate) fn session_timing(
    path: &Path,
    home: &Path,
    session: &Session,
    requests: &[Request],
    compactions: &[i64],
) -> Value {
    let id = native_id(session.native_id()).unwrap_or_else(|| session.native_id().to_owned());
    let capture = SessionCapture::read(path, session.client, &id);
    let status = match &capture {
        Ok(capture) if !capture.runs.is_empty() => "recorded",
        Ok(_) => "journal-only",
        Err(_) => "unavailable",
    };
    let capture = capture.unwrap_or_default();
    let journal = journal_events(session, &id, requests, compactions).ok();
    let hooks = HookLog::read(home, session.client, session.native_id());
    let has_approval_stream = capture.approval_stream || !capture.approvals.is_empty();
    let approvals: Vec<_> = capture
        .approvals
        .iter()
        .map(|approval| {
            let pending = approval.end.is_none()
                && capture
                    .runs
                    .iter()
                    .any(|run| run.id == approval.run && run.live());
            json!({
                "run": approval.run,
                "start": approval.start,
                "end": approval.end,
                "clock": if approval.native_start { "native" } else { "stream-arrival" },
                "resolution": approval.resolution.map(|value| value.key()),
                "pending": pending,
            })
        })
        .collect();
    let (wait_count, wait_ms) = permission_wait(&capture.events);
    let pending = approvals
        .iter()
        .filter(|approval| approval["pending"] == true)
        .count();
    let mut events: Vec<_> = capture
        .events
        .iter()
        .chain(journal.iter().flatten())
        .chain(&hooks.events)
        .collect();
    events.sort_by_key(|event| (event.at, event.end));
    let events: Vec<_> = events
        .into_iter()
        .map(|event| {
            json!({
                "source": event.origin,
                "run": event.recording,
                "kind": event.kind,
                "start": event.at,
                "end": event.end,
                "elapsedMs": event.elapsed,
                "outcome": event.outcome,
                "label": event.label,
            })
        })
        .collect();
    let runs: Vec<_> = capture
        .runs
        .iter()
        .map(|run| {
            let pending = capture
                .approvals
                .iter()
                .any(|approval| approval.run == run.id && approval.end.is_none());
            json!({
                "id": run.id,
                "started": run.started,
                "wallMs": run.elapsed,
                "live": run.live(),
                "status": run_state(run, pending),
                "exitCode": run.exit_code,
                "sessionCount": run.sessions,
                "captureRequested": run.capture,
                "logsReceived": run.logs,
                "tracesReceived": run.spans,
                "rejected": run.rejected,
                "clientVersion": run.version,
                "harnessVersion": run.harness,
                "kernelVersion": run.kernel,
            })
        })
        .collect();
    json!({
        "id": session.key,
        "recordingStatus": status,
        "recordings": runs,
        "journalSpanMs": session.started.zip(session.ended)
            .and_then(|(start, end)| end.checked_sub(start).filter(|elapsed| *elapsed >= 0)),
        "sources": {
            "journal": journal.is_some(),
            "hooks": hooks.status(),
            "otlpLogs": capture.events.iter().any(|event| event.origin == Origin::Log || event.log_evidence),
            "otlpTraces": capture.events.iter().any(|event| event.origin == Origin::Span),
            "approvalStream": has_approval_stream,
        },
        "permissionWait": { "samples": wait_count, "elapsedMs": wait_ms },
        "hostResponse": {
            "pending": has_approval_stream.then_some(pending),
            "elapsedMs": host_response_time(&capture.approvals),
        },
        "approvals": approvals,
        "events": events,
    })
}

fn permission_wait(events: &[Event]) -> (usize, Option<i64>) {
    let waits = events.iter().filter(|event| event.kind == Kind::Wait);
    let n = waits.clone().count();
    (n, (n > 0).then(|| union_ms(waits.map(bounds))))
}

fn host_response_time(approvals: &[Approval]) -> Option<i64> {
    let mut replies = approvals
        .iter()
        .filter_map(|approval| {
            approval
                .resolution
                .filter(|outcome| outcome.host_replied())?;
            Some((approval.start, approval.end?))
        })
        .peekable();
    replies.peek()?;
    Some(union_ms(replies))
}

struct SessionEvidence<'a> {
    session: &'a Session,
    journal: Option<&'a [Event]>,
    hooks: &'a HookLog,
    approval_stream: bool,
    recording_unavailable: bool,
}

fn report(
    client: Client,
    evidence: Option<SessionEvidence<'_>>,
    runs: &[Run],
    events: &[Event],
    ids: &[String],
    approvals: &[Approval],
) -> Report {
    let session = evidence.as_ref().map(|evidence| evidence.session);
    let journal = evidence.as_ref().and_then(|evidence| evidence.journal);
    let heading = match session {
        Some(session) => format!("Time · {} · {}", client.name(), session.short_id()),
        None => format!("Time · {} · Recording #{}", client.name(), runs[0].id),
    };
    let mut rows = Vec::new();
    let has_logs = events
        .iter()
        .any(|event| event.origin == Origin::Log || event.log_evidence);
    let has_spans = events.iter().any(|event| event.origin == Origin::Span);
    let native = has_logs || has_spans;
    let approval_stream = evidence.as_ref().map_or_else(
        || runs.iter().any(|run| run.approval_stream),
        |evidence| evidence.approval_stream,
    );
    let source = match (has_logs, has_spans, session.is_some()) {
        _ if evidence
            .as_ref()
            .is_some_and(|evidence| evidence.recording_unavailable) =>
        {
            "Local recording store unavailable"
        }
        (true, true, _) => "Native OTLP logs + traces",
        (true, false, _) => "Native OTLP logs",
        (false, true, _) => "Native OTLP traces",
        (false, false, true) if runs.is_empty() => "No Lens recording linked",
        (false, false, true) if runs.iter().any(Run::received) => {
            "OTLP received · no linked timing events"
        }
        (false, false, true) if runs.iter().any(|run| run.capture) => "No linked local OTLP",
        (false, false, true) => "Journal timing",
        (false, false, false) => run_source(&runs[0]),
    };
    let mut sources = match (source, journal.is_some()) {
        ("Journal timing", _) | (_, false) => source.to_owned(),
        _ => format!("{source} · journal available"),
    };
    if approval_stream {
        sources.push_str(" · host approval stream");
    }
    rows.push(Row::Fact("Source", sources));
    if let Some(run) = runs.last() {
        let pending = approvals
            .iter()
            .any(|approval| approval.run == run.id && approval.end.is_none());
        rows.push(Row::Fact(
            "Latest recording",
            format!("#{} · {}", run.id, run_state(run, pending)),
        ));
    }
    if let Some(evidence) = &evidence {
        let last = evidence.session.last_request.map_or_else(
            || "Unavailable".into(),
            |at| {
                format!(
                    "{} · ~{} ago",
                    local(Some(at), "%Y-%m-%d %H:%M:%S"),
                    duration(now().saturating_sub(at)),
                )
            },
        );
        rows.push(Row::Fact("Last model request", last));
        rows.push(Row::Fact("Harness hooks", evidence.hooks.coverage()));
    }
    if runs.iter().any(|run| run.rejected > 0) {
        rows.push(Row::Note(
            "Capture may be incomplete · Lens could not record all data.".into(),
        ));
    }
    if native && journal.is_some() {
        rows.push(Row::Note(
            "OTLP covers linked recordings. Journal covers available session history.".into(),
        ));
    }

    rows.push(Row::Section("Operator"));
    let approval_events = approvals_as_events(&mut rows, runs, approvals, approval_stream);
    rows.push(Row::Fact(
        "User-source decisions",
        observed(count(events, Kind::Decision), has_logs),
    ));
    let (wait_count, waiting) = permission_wait(events);
    rows.push(Row::Fact(
        "OTLP permission wait",
        if let Some(waiting) = waiting {
            format!(
                "{} · {wait_count} sampled waits",
                measured_duration(waiting)
            )
        } else if has_spans {
            "No measured waits".into()
        } else if client == Client::Codex && has_logs {
            "Unavailable · decisions only".into()
        } else {
            "Unavailable".into()
        },
    ));
    source_counts(
        &mut rows,
        "Question tools",
        count(events, Kind::Question),
        native,
        journal.map(|events| count(events, Kind::Question)),
    );

    rows.push(Row::Section("Timing"));
    if let Some(session) = session {
        if let Some((start, end)) = session.started.zip(session.ended) {
            rows.push(Row::Fact(
                "Journal span",
                duration(end.saturating_sub(start)),
            ));
        }
        if runs.len() > 1 {
            rows.push(Row::Fact("Recorded launches", runs.len().to_string()));
        }
    }
    if let Some(run) = runs.last() {
        let mut wall = if let Some(elapsed) = run.elapsed {
            duration(elapsed)
        } else if run.live() {
            format!("~{} so far", duration(now().saturating_sub(run.started)))
        } else {
            "Unavailable · client exit was not recorded".into()
        };
        if session.is_some() && run.sessions > 1 {
            wall.push_str(&format!(" · launch covers {} session IDs", run.sessions));
        }
        rows.push(Row::Fact("Latest launch wall", wall));
    }
    let execution = events.iter().filter(|event| {
        event.origin == Origin::Span && matches!(event.kind, Kind::Model | Kind::Tool)
    });
    if execution.clone().next().is_some() {
        rows.push(Row::Fact(
            "Measured activity",
            duration(union_ms(execution.map(bounds))),
        ));
    }
    longest(&mut rows, "Longest tool interval", events, Kind::Tool);
    if let Some(journal) = journal {
        longest(&mut rows, "Longest command", journal, Kind::Command);
        longest(&mut rows, "Longest call → result", journal, Kind::Tool);
    }
    source_counts(
        &mut rows,
        "Failures",
        failures(events),
        native,
        journal.and_then(|events| {
            // Claude logs a failure flag when present. Codex exposes an explicit
            // status/exit code for completed command items.
            let measured = events.iter().any(|event| event.outcome.is_some());
            measured.then(|| failures(events))
        }),
    );
    if client == Client::Codex && session.is_none() && native {
        rows.push(Row::Note(
            "Open the linked session to see requests, shell exit codes and harness hooks.".into(),
        ));
    }
    if session.is_none() {
        if let Some(code) = runs[0].exit_code.filter(|code| *code != 0) {
            rows.push(Row::Fact("Client exit code", code.to_string()));
        }
        if !ids.is_empty() {
            rows.push(Row::Fact("Session IDs", ids.join(", ")));
        }
    }

    let mut activity: Vec<_> = journal
        .into_iter()
        .flatten()
        .chain(evidence.iter().flat_map(|evidence| &evidence.hooks.events))
        .collect();
    activity.sort_by_key(|event| (event.at, event.end));
    let axis = Axis::of(
        events
            .iter()
            .chain(&approval_events)
            .chain(activity.iter().copied()),
    );
    timeline(
        &mut rows,
        "Approval stream",
        &approval_events,
        ids.len() > 1,
        axis,
    );
    timeline(&mut rows, "OTLP timeline", events, ids.len() > 1, axis);

    rows.push(Row::Section("Recording"));
    for run in runs.iter().rev() {
        rows.push(Row::Fact(
            "Provenance",
            format!(
                "#{} · CLI {} · harness {} · kernel {}",
                run.id,
                run.version.as_deref().unwrap_or("unknown"),
                run.harness.as_deref().unwrap_or("unknown"),
                run.kernel.as_deref().unwrap_or("unknown"),
            ),
        ));
        if run.rejected > 0 {
            rows.push(Row::Note(format!(
                "#{} · {} batches or receiver operations failed.",
                run.id, run.rejected
            )));
        }
    }
    timeline(&mut rows, SESSION_TIMELINE, activity, false, axis);
    if !native {
        let note = if evidence
            .as_ref()
            .is_some_and(|evidence| evidence.recording_unavailable)
        {
            "Refresh to retry reading the recording store.".to_owned()
        } else if runs.is_empty() {
            format!("Start a measured launch with lens -- {}.", client.id())
        } else if runs.iter().any(Run::received) {
            "Local OTLP arrived. There are no supported timing events for this selection yet."
                .into()
        } else if runs.iter().any(|run| run.capture && run.live()) {
            "Submit a prompt, then refresh after the client exports an event.".into()
        } else if runs.iter().any(|run| run.capture) {
            "Check whether the client permits a local OTLP destination. Managed settings can route telemetry elsewhere.".into()
        } else if session.is_none() && ids.is_empty() {
            "This recording has no linked session journal yet.".into()
        } else if session.is_none() {
            "Journal timing is available when the linked journal appears in Sessions.".into()
        } else if client == Client::Claude {
            "Claude uses journal timing here. Lens accepts native OTLP when loopback export is already enabled for the launch.".into()
        } else {
            format!(
                "{} timing uses the local journal and linked launch metadata.",
                client.name()
            )
        };
        rows.push(Row::Note(note));
    }
    Report {
        heading,
        rows,
        live_approvals: approval_stream && runs.iter().any(Run::live),
    }
}

fn approvals_as_events(
    rows: &mut Vec<Row>,
    runs: &[Run],
    approvals: &[Approval],
    approval_stream: bool,
) -> Vec<Event> {
    if !approval_stream {
        return Vec::new();
    }
    let active: HashSet<i64> = runs
        .iter()
        .filter(|run| run.live())
        .map(|run| run.id)
        .collect();
    let time = now();
    let pending: Vec<_> = approvals
        .iter()
        .filter(|approval| approval.end.is_none() && active.contains(&approval.run))
        .collect();
    let pending_text = pending
        .iter()
        .map(|approval| approval.start)
        .min()
        .map_or_else(
            || "0 observed".into(),
            |earliest| {
                format!(
                    "{} waiting · oldest {}",
                    pending.len(),
                    duration(time.saturating_sub(earliest))
                )
            },
        );
    rows.push(Row::Fact("Pending approvals", pending_text));
    let response = host_response_time(approvals)
        .map_or_else(|| "No replies observed".into(), measured_duration);
    rows.push(Row::Fact("Host response time", response));
    approvals
        .iter()
        .map(|approval| {
            let still_pending = approval.end.is_none() && active.contains(&approval.run);
            let end = approval
                .end
                .or_else(|| still_pending.then_some(time))
                .unwrap_or(approval.start);
            let result = match approval.resolution {
                Some(resolution) => resolution.label(),
                None if still_pending => "waiting",
                None => "no heartbeat before reply",
            };
            let clock = if approval.native_start {
                "native start"
            } else {
                "stream arrival"
            };
            Event {
                recording: Some(approval.run),
                log_evidence: false,
                session: approval.session.clone(),
                at: approval.start,
                end,
                elapsed: (approval.end.is_some() || still_pending)
                    .then(|| end.saturating_sub(approval.start)),
                kind: Kind::Wait,
                label: format!("{result} · {clock}"),
                outcome: None,
                call: None,
                tool_span: None,
                origin: Origin::ApprovalStream,
            }
        })
        .collect()
}

fn source_counts(
    rows: &mut Vec<Row>,
    label: &'static str,
    native_count: usize,
    native: bool,
    journal_count: Option<usize>,
) {
    let value = match (native, journal_count) {
        (true, Some(journal)) => format!("{native_count} OTLP · {journal} journal"),
        (true, None) => format!("{native_count} OTLP"),
        (false, Some(journal)) => format!("{journal} observed in journal"),
        (false, None) => "Unavailable".to_owned(),
    };
    rows.push(Row::Fact(label, value));
}

fn failures(events: &[Event]) -> usize {
    events
        .iter()
        .filter(|event| event.outcome == Some(Outcome::Failed))
        .count()
}

fn longest(rows: &mut Vec<Row>, label: &'static str, events: &[Event], kind: Kind) {
    if let Some(event) = events
        .iter()
        .filter(|event| event.kind == kind && event.elapsed.is_some())
        .max_by_key(|event| event.elapsed)
    {
        rows.push(Row::Fact(
            label,
            format!(
                "{} · {}",
                event.label,
                measured_duration(event.elapsed.unwrap_or_default())
            ),
        ));
    }
}

#[derive(Clone, Copy, Default)]
struct Axis {
    start: i64,
    end: i64,
}

impl Axis {
    fn of<'a>(mut events: impl Iterator<Item = &'a Event>) -> Self {
        let Some(first) = events.next() else {
            return Self::default();
        };
        events.fold(
            Self {
                start: first.at,
                end: first.end,
            },
            |axis, event| Self {
                start: axis.start.min(event.at),
                end: axis.end.max(event.end),
            },
        )
    }

    fn position(self, time: i64) -> u16 {
        (i128::from(time.saturating_sub(self.start)) * 1000
            / i128::from(self.end.saturating_sub(self.start).max(1)))
        .clamp(0, 1000) as u16
    }
}

fn timeline<'a>(
    rows: &mut Vec<Row>,
    section: &'static str,
    events: impl IntoIterator<Item = &'a Event>,
    multiple: bool,
    axis: Axis,
) {
    let mut events = events.into_iter().peekable();
    if events.peek().is_none() {
        return;
    }
    rows.push(Row::Section(section));
    rows.push(Row::Note(format!(
        "From {} · {} timeline",
        local(Some(axis.start), "%Y-%m-%d %H:%M:%S"),
        duration(axis.end.saturating_sub(axis.start)),
    )));
    if section == SESSION_TIMELINE {
        rows.push(Row::Note(
            "Requests and commands come from the journal. Hooks link by session ID. Call → result gaps can include waits.".into(),
        ));
    } else if multiple {
        rows.push(Row::Note(
            "The suffix on each event identifies its session.".into(),
        ));
    }
    for event in events {
        let result = match event.outcome {
            Some(Outcome::Failed) => " · failed",
            Some(Outcome::Allowed) => " · allowed",
            Some(Outcome::Denied) => " · denied",
            Some(Outcome::Cancelled) => " · cancelled",
            _ => "",
        };
        let ranged = event.end > event.at;
        let label = if multiple {
            let short = &event.session[event.session.len().saturating_sub(6)..];
            format!("{} · {short}", event.label)
        } else {
            event.label.clone()
        };
        rows.push(Row::Activity(Activity {
            offset: format!("+{}", duration(event.at.saturating_sub(axis.start))),
            lane: lane(event),
            label,
            measurement: match event.elapsed {
                Some(elapsed) => format!(" · {}{result}", measured_duration(elapsed)),
                None => result.to_owned(),
            },
            failed: event.outcome == Some(Outcome::Failed),
            start: axis.position(event.at),
            end: axis.position(if ranged { event.end } else { event.at }),
            ranged,
        }));
    }
}

fn count(events: &[Event], kind: Kind) -> usize {
    events.iter().filter(|event| event.kind == kind).count()
}

fn observed(count: usize, covered: bool) -> String {
    match (count, covered) {
        (0, false) => "Unavailable".into(),
        _ => format!("{count} observed"),
    }
}

fn bounds(event: &Event) -> (i64, i64) {
    (event.at, event.end)
}

fn lane(event: &Event) -> &'static str {
    match event.kind {
        Kind::Session => "Session",
        Kind::Prompt => "Prompt",
        Kind::Turn => "Turn",
        Kind::Model if event.origin == Origin::Journal => "Request",
        Kind::Model => "Model",
        Kind::Transport => "Transport",
        Kind::Tool if event.origin == Origin::Journal => "Call → result",
        Kind::Tool => "Tool",
        Kind::ToolIdentity => "Tool identity",
        Kind::Command => "Command",
        Kind::Decision => "Permission",
        Kind::Wait => "Waiting",
        Kind::Question => "Question",
        Kind::Compaction => "Compaction",
        Kind::Failure => "Failure",
        Kind::Hook => "Hook",
    }
}

fn duration(ms: i64) -> String {
    let ms = ms.max(0);
    match ms {
        0..=999 => format!("{ms}ms"),
        1000..=59_999 => format!("{}.{:01}s", ms / 1000, ms % 1000 / 100),
        60_000..=3_599_999 => format!("{}m {:02}s", ms / 60_000, ms / 1000 % 60),
        3_600_000..=86_399_999 => format!("{}h {:02}m", ms / 3_600_000, ms / 60_000 % 60),
        _ => format!("{}d {:02}h", ms / 86_400_000, ms / 3_600_000 % 24),
    }
}

fn measured_duration(ms: i64) -> String {
    if ms == 0 { "<1ms".into() } else { duration(ms) }
}

fn journal_events(
    session: &Session,
    id: &str,
    requests: &[Request],
    compactions: &[i64],
) -> Result<Vec<Event>> {
    let point = |kind, label, at| Event::point(id, at, kind, label, Origin::Journal);
    let mut events = Vec::new();
    events.extend(requests.iter().enumerate().filter_map(|(number, request)| {
        Some(point(
            Kind::Model,
            format!("Request #{}", number + 1),
            request.at?,
        ))
    }));
    if session.client == Client::Gemini {
        events.sort_by_key(|event| event.at);
        return Ok(events);
    }
    let mut calls = HashMap::new();
    let mut completed = HashSet::new();
    journal::scan(
        &session.path,
        session.stamp,
        0,
        session.offset,
        |offset, line| {
            let provider;
            let (at, marks) = if matches!(
                session.client,
                Client::Qwen | Client::Kimi | Client::Antigravity
            ) {
                let markers: &[&[u8]] = if session.client == Client::Antigravity {
                    &[b"\"USER_INPUT\"", b"\"CHECKPOINT\""]
                } else if session.client == Client::Qwen {
                    &[
                        b"\"functionCall\"",
                        b"\"tool_result\"",
                        b"\"chat_compression\"",
                        b"\"user\"",
                    ]
                } else {
                    &[
                        b"\"tool.call\"",
                        b"\"tool.result\"",
                        b"\"context.apply_compaction\"",
                        b"\"turn.prompt\"",
                    ]
                };
                provider = providers::read_record(line, markers);
                let Some(record) = provider.as_ref() else {
                    return Ok(());
                };
                let Some(at) = providers::record_time(session.client, record) else {
                    return Ok(());
                };
                if providers::prompt(session.client, record).is_some() {
                    events.push(point(Kind::Prompt, "User prompt".into(), at));
                }
                let marks = providers::tool_events(session.client, record)
                    .into_iter()
                    .map(|event| match event {
                        providers::ToolEvent::Call {
                            id,
                            name,
                            arguments,
                        } => ToolMark::Call(
                            id,
                            name,
                            arguments
                                .and_then(|args| args.get("command"))
                                .and_then(detail::recorded_check),
                        ),
                        providers::ToolEvent::Result { id, failed, .. } => {
                            ToolMark::Result(id, failed)
                        }
                    })
                    .collect();
                (at, marks)
            } else {
                let Ok(frame) = Frame::read(line) else {
                    return Ok(());
                };
                let Some(at) = frame.time().filter(|_| !frame.sidechain) else {
                    return Ok(());
                };
                if session.client == Client::Codex
                    && frame.kind == "event_msg"
                    && let Some(mark) = frame
                        .payload
                        .and_then(|raw| codex_journal_mark(raw.get(), at))
                {
                    let mut event = point(mark.kind, mark.label, mark.at);
                    event.end = mark.end;
                    event.elapsed = mark.elapsed;
                    event.outcome = mark.outcome;
                    events.push(event);
                }
                (at, detail::timing_marks(session.client, &frame))
            };
            if compactions.binary_search(&offset).is_ok() {
                events.push(point(Kind::Compaction, "Context compacted".into(), at));
            }
            for mark in marks {
                match mark {
                    ToolMark::Call(call, name, check) if !completed.contains(call) => {
                        let kind = if question_tool(name) {
                            Kind::Question
                        } else {
                            Kind::Tool
                        };
                        let name = check.or_else(|| identifier(name, 96)).unwrap_or("Tool");
                        calls
                            .entry(call.to_owned())
                            .or_insert_with(|| point(kind, name.into(), at));
                    }
                    ToolMark::Result(call, failed) if !completed.contains(call) => {
                        if let Some(mut event) = calls.remove(call) {
                            if at >= event.at {
                                event.end = at;
                                event.elapsed = Some(at - event.at);
                            }
                            if let Some(failed) = failed {
                                event.outcome =
                                    Some(if failed { Outcome::Failed } else { Outcome::Ok });
                            }
                            completed.insert(call.to_owned());
                            events.push(event);
                        }
                    }
                    _ => {}
                }
            }
            Ok(())
        },
    )?;
    for (_, mut call) in calls {
        call.label.push_str(" · result unobserved");
        events.push(call);
    }
    events.sort_by_key(|event| (event.at, event.end));
    Ok(events)
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum CodexJournalEvent {
    TaskComplete {
        duration_ms: Option<i64>,
    },
    ItemCompleted {
        item: CommandItem,
        started_at_ms: Option<i64>,
        completed_at_ms: Option<i64>,
    },
}

#[derive(Deserialize)]
#[serde(tag = "type")]
enum CommandItem {
    #[serde(alias = "command_execution")]
    CommandExecution {
        command: Option<serde_json::Value>,
        duration: Option<std::time::Duration>,
        exit_code: Option<i64>,
        status: Option<String>,
    },
}

struct JournalMark {
    kind: Kind,
    label: String,
    at: i64,
    end: i64,
    elapsed: Option<i64>,
    outcome: Option<Outcome>,
}

fn codex_journal_mark(payload: &str, at: i64) -> Option<JournalMark> {
    match serde_json::from_str(payload).ok()? {
        CodexJournalEvent::TaskComplete { duration_ms } => Some(JournalMark {
            kind: Kind::Turn,
            label: "Turn wall time".into(),
            at,
            end: at,
            elapsed: duration_ms.filter(|value| *value >= 0),
            outcome: None,
        }),
        CodexJournalEvent::ItemCompleted {
            item:
                CommandItem::CommandExecution {
                    command,
                    duration,
                    exit_code,
                    status,
                },
            started_at_ms,
            completed_at_ms,
        } => {
            let end = completed_at_ms.filter(|time| *time > 0).unwrap_or(at);
            let start = started_at_ms
                .filter(|time| (1..=end).contains(time))
                .unwrap_or(end);
            let outcome = match (status.as_deref(), exit_code) {
                (Some("declined"), _) => Some(Outcome::Denied),
                (Some("failed"), _) => Some(Outcome::Failed),
                (_, Some(0)) => Some(Outcome::Ok),
                (_, Some(_)) => Some(Outcome::Failed),
                _ => None,
            };
            let check = command.as_ref().and_then(detail::recorded_check);
            let label = check.unwrap_or("Shell command");
            Some(JournalMark {
                kind: Kind::Command,
                label: exit_code
                    .map_or_else(|| label.into(), |code| format!("{label} · exit {code}")),
                at: start,
                end,
                elapsed: duration.and_then(|duration| i64::try_from(duration.as_millis()).ok()),
                outcome,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failure_count_identifies_the_observed_source() {
        let mut rows = Vec::new();
        source_counts(&mut rows, "Failures", 0, true, None);
        source_counts(&mut rows, "Failures", 0, true, Some(3));
        assert!(matches!(&rows[0], Row::Fact("Failures", text) if text == "0 OTLP"));
        assert!(matches!(&rows[1], Row::Fact("Failures", text) if text == "0 OTLP · 3 journal"));
    }

    #[test]
    fn command_failure_uses_the_client_status_and_exit_code() {
        let mark = codex_journal_mark(
            r#"{"type":"item_completed","started_at_ms":10,"completed_at_ms":33,"item":{"type":"CommandExecution","duration":{"secs":0,"nanos":23000000},"status":"failed","exit_code":1,"aggregated_output":"private"}} "#,
            34,
        ).unwrap();
        assert_eq!(mark.kind, Kind::Command);
        assert_eq!(mark.outcome, Some(Outcome::Failed));
        assert_eq!(mark.elapsed, Some(23));
        assert_eq!((mark.at, mark.end), (10, 33));
        assert!(!mark.label.contains("private"));
    }
}
