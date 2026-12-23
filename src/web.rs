//! Local web dashboard started by `lens watch`.
//!
//! The server listens on loopback only, answers requests whose Host names
//! that loopback address, and sends no cross-origin headers, so other sites
//! cannot read its responses. Pages and components are the design board
//! files compiled into the binary. The API derives everything from the local
//! index and journals at request time and persists nothing new.

use std::collections::HashMap;
use std::io::{Cursor, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use chrono::Utc;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tiny_http::{Header, Method, Request as HttpRequest, Response, Server, StatusCode};

use crate::detail;
use crate::facts::Reader;
use crate::index::{Facts, Index, Request, Session, SessionLookupError};
use crate::journal::{Client, Discovery};
use crate::mask::mask;
use crate::messages::{Kind, Ordered};
use crate::snapshot::Snapshot;
use crate::story::{Parts, Price, Story};
use crate::tui::reader::visible_project;

const PORT: u16 = 7341;
const DAY_MS: i64 = 86_400_000;
const GROWTH_POINTS: usize = 48;
const DETAILS_LIMIT: usize = 3;

const TOKENS_CSS: &str = include_str!("../design/dashboard/tokens.css");
const COMPONENTS_CSS: &str = include_str!("../design/dashboard/components.css");
const LENS_JS: &str = include_str!("../design/dashboard/lens.js");
const DASH_CSS: &str = include_str!("../design/dashboard/dash.css");
const DASH_JS: &str = include_str!("../design/dashboard/dash.js");
const HOME_JS: &str = include_str!("../design/dashboard/home.js");

pub struct Sources {
    pub home: PathBuf,
    pub claude: PathBuf,
    pub codex: PathBuf,
}

pub fn run(db: &Path, sources: Sources, port: Option<u16>, out: &mut dyn Write) -> Result<()> {
    let index = Index::open(db)?;
    let listener = match port {
        // A chosen port is a promise: say when it is taken.
        Some(port) => TcpListener::bind(("127.0.0.1", port))
            .with_context(|| format!("open local port {port} for the dashboard"))?,
        None => TcpListener::bind(("127.0.0.1", PORT))
            .or_else(|_| TcpListener::bind(("127.0.0.1", 0)))
            .context("open a local port for the dashboard")?,
    };
    let port = listener.local_addr()?.port();
    let server = Server::from_listener(listener, None).map_err(anyhow::Error::from_boxed)?;
    writeln!(out, "Lens dashboard: http://127.0.0.1:{port}/")?;
    writeln!(
        out,
        "Serving local sessions on loopback. Press Ctrl+C to stop."
    )?;
    out.flush()?;
    let mut app = App::new(index, db, sources);
    app.port = port;
    for request in server.incoming_requests() {
        let response = app.route(&request);
        let _ = request.respond(response);
    }
    Ok(())
}

/// Builds the dashboard data from the index and journals. `lens mcp` reuses
/// it without the HTTP layer, so both read the same derived views.
pub(crate) struct App {
    index: Index,
    db: PathBuf,
    sources: Sources,
    port: u16,
    projects: HashMap<String, String>,
    details: HashMap<String, SessionDetail>,
    stories: HashMap<String, (crate::journal::FileStamp, Opened)>,
    reader: Reader,
}

/// One session as the page shows it, with its subagents.
struct Opened {
    story: Story,
    revision: String,
    agents: Vec<crate::subagents::Agent>,
    unread: usize,
}

struct SessionDetail {
    stamp: crate::journal::FileStamp,
    recording_key: String,
    value: Value,
    ordered: Ordered,
    snapshot: Option<Snapshot>,
    incoming: Vec<Vec<LinkedCall>>,
}

struct LinkedCall {
    id: String,
    call: Value,
}

#[derive(Debug)]
enum SelectionError {
    SessionIdRequired,
    JournalUnavailable,
    RequestUnavailable,
    CallUnavailable,
    SessionChanged,
}

impl std::fmt::Display for SelectionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::SessionIdRequired => "A session ID is required.",
            Self::JournalUnavailable => {
                "The session journal is unavailable. Refresh Sessions to find its current location."
            }
            Self::RequestUnavailable => "The selected request is unavailable.",
            Self::CallUnavailable => {
                "This call is no longer in the log. Refresh the session and open it again."
            }
            Self::SessionChanged => "The session changed. Refresh it before reopening the request.",
        })
    }
}

impl std::error::Error for SelectionError {}

type Reply = Response<Cursor<Vec<u8>>>;

fn reply(status: u16, content_type: &str, body: impl Into<Vec<u8>>) -> Reply {
    let header = |name: &str, value: &str| Header::from_bytes(name, value).expect("static header");
    Response::from_data(body.into())
        .with_status_code(StatusCode(status))
        .with_header(header("Content-Type", content_type))
        .with_header(header("Cache-Control", "no-store"))
        .with_header(header("X-Content-Type-Options", "nosniff"))
        .with_header(header("Referrer-Policy", "no-referrer"))
        .with_header(header("Cross-Origin-Resource-Policy", "same-origin"))
        .with_header(header(
            "Content-Security-Policy",
            concat!(
                "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; ",
                "img-src 'self' data:; connect-src 'self'; frame-ancestors 'none'; ",
                "base-uri 'none'; form-action 'none'"
            ),
        ))
}

fn json_reply(status: u16, value: &Value) -> Reply {
    reply(status, "application/json; charset=utf-8", value.to_string())
}

fn page(title: &str, call: &str) -> String {
    format!(
        "<!doctype html>\n<html lang=\"en\">\n<head>\n  <meta charset=\"utf-8\">\n  \
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n  \
         <title>Lens · {title}</title>\n  <link rel=\"stylesheet\" href=\"/assets/tokens.css\">\n  \
         <link rel=\"stylesheet\" href=\"/assets/components.css\">\n</head>\n<body>\n  \
         <div id=\"app\" data-lens-page=\"{call}\"></div>\n  <script src=\"/assets/lens.js\"></script>\n  \
         </body>\n</html>\n"
    )
}

const HOME_PAGE: &str = concat!(
    "<!doctype html>\n<html lang=\"en\">\n<head>\n  <meta charset=\"utf-8\">\n",
    "  <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n",
    "  <title>Lens · Home</title>\n  <link rel=\"icon\" href=\"data:,\">\n",
    "  <link rel=\"stylesheet\" href=\"/assets/tokens.css\">\n",
    "  <link rel=\"stylesheet\" href=\"/assets/components.css\">\n",
    "  <link rel=\"stylesheet\" href=\"/assets/dash.css\">\n</head>\n",
    "<body class=\"dx-page\">\n  <div id=\"app\" data-dash></div>\n",
    "  <script src=\"/assets/dash.js\"></script>\n",
    "  <script src=\"/assets/home.js\"></script>\n</body>\n</html>\n"
);

impl App {
    pub(crate) fn new(index: Index, db: &Path, sources: Sources) -> Self {
        Self {
            index,
            db: db.to_owned(),
            sources,
            port: 0,
            projects: HashMap::new(),
            details: HashMap::new(),
            stories: HashMap::new(),
            reader: Reader::new(),
        }
    }

    /// The home directory that project paths are shown relative to.
    pub(crate) fn home(&self) -> &Path {
        &self.sources.home
    }

    fn route(&mut self, request: &HttpRequest) -> Reply {
        let mut hosts = request
            .headers()
            .iter()
            .filter(|header| header.field.equiv("Host"))
            .map(|header| header.value.as_str());
        let allowed = [
            format!("127.0.0.1:{}", self.port),
            format!("localhost:{}", self.port),
        ];
        if !hosts
            .next()
            .is_some_and(|host| allowed.iter().any(|allowed| allowed == host))
            || hosts.next().is_some()
        {
            return reply(403, "text/plain; charset=utf-8", "Forbidden host\n");
        }
        if *request.method() != Method::Get {
            return reply(405, "text/plain; charset=utf-8", "Method not allowed\n");
        }
        let (path, query) = request.url().split_once('?').unwrap_or((request.url(), ""));
        let query = parse_query(query);
        match path {
            "/" | "/home.html" => reply(200, "text/html; charset=utf-8", HOME_PAGE),
            "/sessions.html" => reply(
                200,
                "text/html; charset=utf-8",
                page("Sessions", "sessions"),
            ),
            "/overview.html" => reply(
                200,
                "text/html; charset=utf-8",
                page("Overview", "overview"),
            ),
            "/session.html" => reply(200, "text/html; charset=utf-8", page("Session", "session")),
            "/assets/tokens.css" => reply(200, "text/css; charset=utf-8", TOKENS_CSS),
            "/assets/components.css" => reply(200, "text/css; charset=utf-8", COMPONENTS_CSS),
            "/assets/dash.css" => reply(200, "text/css; charset=utf-8", DASH_CSS),
            "/assets/dash.js" => reply(200, "text/javascript; charset=utf-8", DASH_JS),
            "/assets/home.js" => reply(200, "text/javascript; charset=utf-8", HOME_JS),
            "/assets/lens.js" => reply(200, "text/javascript; charset=utf-8", LENS_JS),
            "/api/sessions" => self.api(|app| app.sessions(&query)),
            "/api/overview" => self.api(|app| app.overview(&query)),
            "/api/context" => self.api(|app| {
                let id = query.get("id").map(String::as_str).unwrap_or_default();
                app.context(id, &query)
            }),
            "/api/session" => self.api(|app| {
                let id = query.get("id").map(String::as_str).unwrap_or_default();
                app.session(id)
            }),
            "/api/home" => self.api(|app| app.home_data(&query)),
            "/api/facts" => self.api(|app| app.facts(&query)),
            "/api/call" => self.api(|app| app.call(&query)),
            "/api/story" => self.api(|app| {
                let id = query.get("id").map(String::as_str).unwrap_or_default();
                app.story(id)
            }),
            "/api/timing" => self.api(|app| {
                let id = query.get("id").map(String::as_str).unwrap_or_default();
                app.timing(id)
            }),
            _ => reply(404, "text/plain; charset=utf-8", "Not found\n"),
        }
    }

    fn api(&mut self, build: impl FnOnce(&mut Self) -> Result<Value>) -> Reply {
        match build(self) {
            Ok(value) => json_reply(200, &value),
            Err(error) => {
                let reason = match error.downcast_ref::<SelectionError>() {
                    Some(SelectionError::SessionIdRequired) => Some((400, "session-id-required")),
                    Some(SelectionError::JournalUnavailable) => Some((404, "journal-unavailable")),
                    Some(SelectionError::RequestUnavailable) => Some((404, "request-unavailable")),
                    Some(SelectionError::CallUnavailable) => Some((404, "call-unavailable")),
                    Some(SelectionError::SessionChanged) => Some((409, "session-changed")),
                    None => match error.downcast_ref::<SessionLookupError>() {
                        Some(SessionLookupError::Missing(_)) => Some((404, "session-unavailable")),
                        Some(SessionLookupError::Ambiguous { .. }) => {
                            Some((409, "session-ambiguous"))
                        }
                        None => None,
                    },
                };
                if let Some((status, code)) = reason {
                    json_reply(status, &json!({ "error": error.to_string(), "code": code }))
                } else {
                    json_reply(500, &json!({ "error": format!("{error:#}") }))
                }
            }
        }
    }

    fn project(&mut self, cwd: Option<&str>) -> String {
        let Some(cwd) = cwd else {
            return "—".into();
        };
        let home = &self.sources.home;
        self.projects
            .entry(cwd.to_owned())
            .or_insert_with(|| visible_project(cwd, home))
            .clone()
    }

    pub(crate) fn sessions(&mut self, query: &HashMap<String, String>) -> Result<Value> {
        let discovery = Discovery::read(
            &self.sources.home,
            &self.sources.claude,
            &self.sources.codex,
        );
        let refresh = self.index.refresh(&discovery)?;
        let now = Utc::now().timestamp_millis();
        let (cutoff, client) = period_filter(query, now);
        let (overview, series) = self.index.dashboard_input(cutoff, now, client)?;
        let titles = crate::titles::read(&self.sources.codex, &overview.sessions);
        let recorded = crate::telemetry::recorded_session_keys(&self.db);
        let mut sessions = Vec::with_capacity(overview.sessions.len());
        for session in &overview.sessions {
            let Some(series) = series.get(&session.key) else {
                continue;
            };
            let inputs = series.inputs.as_slice();
            let peak_request = inputs
                .iter()
                .enumerate()
                .max_by_key(|(i, input)| (**input, std::cmp::Reverse(*i)))
                .map(|(i, _)| i + 1);
            let project = self.project(session.cwd.as_deref());
            let recording = recording_status(
                &recorded,
                &crate::telemetry::session_key_for_recording(session),
            );
            sessions.push(json!({
                "id": session.key,
                "short": session.short_id(),
                "name": titles.get(&session.key)
                    .map_or_else(|| session.project().to_owned(), |name| mask(name).0),
                "project": project,
                "client": session.client.id(),
                "model": session.model,
                "created": session.started,
                "last": session.last_request.or(session.ended),
                "requests": session.requests,
                "peak": session.peak,
                "peakRequest": peak_request,
                "sumInput": inputs.iter().sum::<i64>(),
                "cacheShare": cache_share(session),
                "compactions": session.compactions,
                "span": span(session),
                "growth": downsample(inputs, GROWTH_POINTS),
                "recorded": recording == "recorded",
                "recordingStatus": recording,
                "automation": (session.client == Client::Codex
                    && session.model.as_deref() == Some("codex-auto-review")).then_some("approval-review"),
                "periodUsage": {
                    "requests": series.period_requests,
                    "input": series.period_input,
                    "cached": series.period_cached,
                    "cacheEligibleInput": series.period_cache_input,
                },
            }));
        }
        Ok(json!({
            "now": now,
            "sessions": sessions,
            "empty": overview.empty,
            "unreadable": refresh.unreadable,
            "roots": discovery.roots_found,
            "periodStart": cutoff,
        }))
    }

    /// The period overview: lifetime figures of the sessions active in the
    /// period, their hourly activity, the typical input by request number
    /// and Harness labels from recorded launches. Index data only.
    pub(crate) fn overview(&mut self, query: &HashMap<String, String>) -> Result<Value> {
        let discovery = Discovery::read(
            &self.sources.home,
            &self.sources.claude,
            &self.sources.codex,
        );
        let refresh = self.index.refresh(&discovery)?;
        let now = Utc::now().timestamp_millis();
        let (cutoff, client) = period_filter(query, now);
        let include_automated = query.get("automated").is_some_and(|value| value == "all");
        let timelines = self.index.period_timelines(cutoff, client)?;
        let listed: Vec<Session> = timelines.iter().map(|(s, _, _)| s.clone()).collect();
        let titles = crate::titles::read(&self.sources.codex, &listed);
        let recorded = crate::telemetry::recorded_session_keys(&self.db);
        let (harness, launches) = crate::telemetry::harness_labels(&self.db).unwrap_or_default();
        let mut activity = crate::overview::Activity::default();
        let mut series = Vec::new();
        let mut sessions = Vec::new();
        let mut hidden = 0;
        for (session, requests, compactions) in &timelines {
            let automation = (session.client == Client::Codex
                && session.model.as_deref() == Some("codex-auto-review"))
            .then_some("approval-review");
            if automation.is_some() && !include_automated {
                hidden += 1;
                continue;
            }
            activity.add(session.client.id(), requests, cutoff, now);
            series.push(requests.iter().map(|r| r.usage.input).collect::<Vec<_>>());
            let recording_key = crate::telemetry::session_key_for_recording(session);
            let mut row =
                crate::overview::session_figures(session, requests, compactions, cutoff, Some(now));
            row["id"] = json!(session.key);
            row["short"] = json!(session.short_id());
            row["name"] = json!(
                titles
                    .get(&session.key)
                    .cloned()
                    .unwrap_or_else(|| session.project().to_owned())
            );
            row["project"] = json!(self.project(session.cwd.as_deref()));
            row["client"] = json!(session.client.id());
            row["model"] = json!(session.model);
            row["created"] = json!(session.started);
            row["last"] = json!(session.last_request.or(session.ended));
            row["automation"] = json!(automation);
            row["recordingStatus"] = json!(recording_status(&recorded, &recording_key));
            row["harness"] = json!(harness.get(&recording_key));
            sessions.push(row);
        }
        Ok(json!({
            "now": now,
            "periodStart": cutoff,
            "sessions": sessions,
            "hiddenAutomated": hidden,
            "activity": activity.json(),
            "curve": crate::overview::input_curve(&series),
            "harness": launches.iter().map(|(label, first, count)| json!({
                "label": label, "firstLaunch": first, "launches": count,
            })).collect::<Vec<_>>(),
            "idleGapMs": crate::overview::IDLE_GAP_MS,
            "unreadable": refresh.unreadable,
            "roots": discovery.roots_found,
        }))
    }

    pub(crate) fn session(&mut self, id: &str) -> Result<Value> {
        let key = self.find(id)?;
        let detail = self.session_detail(&key)?;
        let recording_key = detail.recording_key.clone();
        let mut value = detail.value.clone();
        if value["client"] == Client::Claude.id() {
            let references = self.reference_windows();
            if let Some(requests) = value["requests"].as_array_mut() {
                for request in requests.iter_mut().filter(|q| q["window"].is_null()) {
                    if let Some(window) = request["model"]
                        .as_str()
                        .and_then(|model| references.get(model))
                    {
                        request["window"] = json!(window);
                        request["windowSource"] = json!("baseline");
                    }
                }
            }
        }
        let recording = recording_status(
            &crate::telemetry::recorded_session_keys(&self.db),
            &recording_key,
        );
        value["recorded"] = json!(recording == "recorded");
        value["recordingStatus"] = json!(recording);
        value["now"] = json!(Utc::now().timestamp_millis());
        Ok(value)
    }

    /// Every session active in the period, in slots. Index data only.
    fn home_data(&mut self, query: &HashMap<String, String>) -> Result<Value> {
        let discovery = Discovery::read(
            &self.sources.home,
            &self.sources.claude,
            &self.sources.codex,
        );
        // After reading the journals the page asks again without a refresh,
        // so the figures still belong to the listed revisions.
        let unreadable = if query.get("settled").is_some_and(|v| v == "1") {
            0
        } else {
            self.index.refresh(&discovery)?.unreadable
        };
        let stored = self.index.facts(Facts::Session)?;
        let now = Utc::now().timestamp_millis();
        let period = query.get("period").map_or("7d", String::as_str);
        let since = crate::home::period_start(period, now);
        let timelines = self.index.period_timelines(since, None)?;
        let listed: Vec<Session> = timelines.iter().map(|(s, _, _)| s.clone()).collect();
        let titles = crate::titles::read(&self.sources.codex, &listed);
        let mut sessions = Vec::with_capacity(timelines.len());
        let mut pending = 0;
        let mut subagents = self.index.facts(Facts::Subagents)?;
        let mut save = Vec::new();
        let mut unread = 0;
        for (session, requests, compactions) in &timelines {
            let times = crate::home::times(requests, session.started);
            let cuts = crate::story::cuts(requests, compactions);
            let mut slots = crate::home::slots(requests, &times, &cuts, since);
            // Subagents are read here and not in the background, so that no
            // total appears without them first.
            let (files, stamp) = crate::subagents::files(session);
            let mut sub = Value::Null;
            if !files.is_empty() {
                sub = match subagents.remove(&session.key) {
                    Some((revision, Some(data))) if revision == stamp => {
                        serde_json::from_str(&data)?
                    }
                    _ => {
                        let (agents, unread) =
                            crate::subagents::collect(&files, requests, None, false);
                        let figures = crate::subagents::figures(&agents, unread);
                        // A log that is being written is read again next time.
                        if unread == 0 {
                            save.push((session.key.clone(), stamp, Some(figures.to_string())));
                        }
                        figures
                    }
                };
                unread += sub["unread"].as_u64().unwrap_or(0);
            }
            crate::subagents::merge(&mut slots, &mut Value::Null, &sub, since);
            if slots.is_empty() {
                continue;
            }
            let mut facts = Value::Null;
            match stored.get(&session.key) {
                Some((revision, data)) if *revision == facts_revision(session) => {
                    if let Some(data) = data {
                        facts = serde_json::from_str(data)?;
                    }
                }
                _ => pending += 1,
            }
            if let (Some(since), Some(rows)) =
                (since, facts.get_mut("rows").and_then(Value::as_array_mut))
            {
                rows.retain(|row| row[0].as_i64().is_some_and(|at| at >= since));
            }
            let price = facts["price"].as_array().map(|price| Price {
                usd: price[0].as_f64().unwrap_or(0.0),
                input: price[1].as_i64().unwrap_or(0),
                incomplete: price[2] == true,
                ..Price::default()
            });
            crate::subagents::merge(&mut Vec::new(), &mut facts, &sub, since);
            let sum = |column: usize| -> i64 {
                sub["rows"].as_array().map_or(0, |rows| {
                    rows.iter().filter_map(|row| row[column].as_i64()).sum()
                })
            };
            let total = requests.iter().map(|r| r.usage.input).sum::<i64>() + sum(1);
            sessions.push(json!({
                "price": price.map(|price| price.json(total)),
                "facts": facts,
                "id": session.key,
                "name": titles.get(&session.key).cloned().unwrap_or_else(|| session.project().to_owned()),
                "project": self.project(session.cwd.as_deref()),
                "client": session.client.id(),
                "review": session.client == Client::Codex
                    && session.model.as_deref() == Some("codex-auto-review"),
                "first": times.first(),
                "last": times.last(),
                "total": total,
                "requests": requests.len(),
                "peak": session.peak,
                "firstCut": cuts.first(),
                "curve": crate::home::ordinals()
                    .map_while(|n| requests.get(n - 1))
                    .map(|r| r.usage.input)
                    .collect::<Vec<_>>(),
                "slots": slots,
            }));
        }
        if !save.is_empty() {
            self.index.save_facts(Facts::Subagents, &save)?;
        }
        Ok(json!({
            "now": now,
            "period": period,
            "unreadSubagents": unread,
            "since": since,
            "slotMs": crate::home::SLOT_MS,
            "slotFields": crate::home::SLOT_FIELDS,
            "ordinals": crate::home::ordinals().collect::<Vec<_>>(),
            "sessions": sessions,
            "factFields": crate::facts::FIELDS,
            "classes": crate::story::CLASS_IDS,
            "pending": pending,
            "empty": self.index.overview(since, None, true)?.empty,
            "unreadable": unreadable,
            "roots": discovery.roots_found,
        }))
    }

    /// Reads the journals of a period that changed since their figures were
    /// stored, a batch at a time. The page asks until nothing is pending.
    fn facts(&mut self, query: &HashMap<String, String>) -> Result<Value> {
        let mut save = Vec::new();
        for done in self.reader.take() {
            let attempts = self
                .reader
                .attempts
                .entry(done.session.clone())
                .or_default();
            *attempts += 1;
            if done.changed && *attempts < crate::facts::ATTEMPTS {
                self.index.refresh_session(&done.session)?;
                continue;
            }
            self.reader.attempts.remove(&done.session);
            save.push((
                done.session,
                done.revision,
                done.figures.map(|figures| figures.to_string()),
            ));
        }
        if !save.is_empty() {
            self.index.save_facts(Facts::Session, &save)?;
        }
        let now = Utc::now().timestamp_millis();
        let period = query.get("period").map_or("7d", String::as_str);
        let since = crate::home::period_start(period, now);
        let mut sessions = self.index.overview(since, None, true)?.sessions;
        sessions.retain(|s| since.is_none_or(|since| s.last_request.is_none_or(|at| at >= since)));
        let stored = self.index.facts(Facts::Session)?;
        let total = sessions.len();
        sessions.retain(|session| {
            stored
                .get(&session.key)
                .is_none_or(|(revision, _)| *revision != facts_revision(session))
        });
        let pending = sessions.len();
        let mut jobs = Vec::new();
        for session in &sessions {
            if self.reader.busy() + jobs.len() >= crate::facts::QUEUE {
                break;
            }
            if !self.reader.has(&session.key) {
                let timeline = self.index.timeline(&session.key)?;
                jobs.push((facts_revision(&timeline.0), timeline));
            }
        }
        self.reader.add(&self.sources.codex, jobs);
        Ok(json!({ "total": total, "pending": pending }))
    }

    /// One session as iterations, calls and the context of every request.
    fn story(&mut self, id: &str) -> Result<Value> {
        let key = self.find(id)?;
        self.index.refresh_session(&key)?;
        let (session, requests, compactions) = self.index.timeline(&key)?;
        if !std::fs::symlink_metadata(&session.path).is_ok_and(|meta| meta.is_file()) {
            return Err(SelectionError::JournalUnavailable.into());
        }
        let (files, revision) = crate::subagents::files(&session);
        if self
            .stories
            .get(&key)
            .is_none_or(|(stamp, opened)| *stamp != session.stamp || opened.revision != revision)
        {
            let (agents, unread) =
                crate::subagents::collect(&files, &requests, session.cwd.as_deref(), true);
            let opened = Opened {
                story: tell(&self.sources.codex, &session, requests, &compactions)?,
                revision,
                agents,
                unread,
            };
            if self.stories.len() >= DETAILS_LIMIT {
                self.stories.clear();
            }
            self.stories.insert(key.clone(), (session.stamp, opened));
        }
        let titles = crate::titles::read(&self.sources.codex, std::slice::from_ref(&session));
        let opened = &self.stories[&key].1;
        let mut value = opened.story.json();
        value["agents"] = crate::subagents::json(&opened.agents, &opened.story.calls);
        let input = opened
            .story
            .requests
            .iter()
            .chain(opened.agents.iter().flat_map(|agent| &agent.requests))
            .map(|request| request.usage.input)
            .sum();
        value["price"] = json!(opened.story.price.map(|price| price.json(input)));
        value["unreadSubagents"] = json!(opened.unread);
        value["id"] = json!(session.key);
        value["name"] = json!(
            titles
                .get(&session.key)
                .map_or_else(|| session.project().to_owned(), |name| mask(name).0)
        );
        value["project"] = json!(self.project(session.cwd.as_deref()));
        value["client"] = json!(session.client.id());
        value["model"] = json!(session.model);
        value["now"] = json!(Utc::now().timestamp_millis());
        Ok(value)
    }

    /// The input and output of one call, read from the log now. The text is
    /// masked, sent to this page only and not kept.
    fn call(&mut self, query: &HashMap<String, String>) -> Result<Value> {
        let id = query
            .get("id")
            .filter(|id| !id.is_empty())
            .ok_or(SelectionError::SessionIdRequired)?;
        let wanted = query.get("call").map_or("", String::as_str);
        let key = self.find(id)?;
        // A growing log keeps its records, so an opened story stays usable.
        let known = |app: &Self| {
            app.stories.get(&key).is_some_and(|(_, opened)| {
                opened.story.calls.iter().any(|call| call.key == wanted)
                    || crate::subagents::find(&opened.agents, wanted).is_some()
            })
        };
        if !known(self) {
            self.story(&key)?;
        }
        let session = self.index.session(&key)?;
        let opened = &self.stories[&key].1;
        let (path, call) = opened
            .story
            .calls
            .iter()
            .find(|call| call.key == wanted)
            .map(|call| (session.path.as_path(), call))
            .or_else(|| crate::subagents::find(&opened.agents, wanted))
            .ok_or(SelectionError::CallUnavailable)?;
        crate::call::open(session.client, path, call)?
            .ok_or_else(|| SelectionError::CallUnavailable.into())
    }

    /// Lifetime figures of one session, as on Overview.
    pub(crate) fn session_figures(&mut self, id: &str) -> Result<Value> {
        let key = self.find(id)?;
        self.index.refresh_session(&key)?;
        let (session, requests, compactions) = self.index.timeline(&key)?;
        Ok(crate::overview::session_figures(
            &session,
            &requests,
            &compactions,
            None,
            None,
        ))
    }

    /// Journal-order message items of one session, without tool attribution
    /// or snapshots. Message search reads prompt labels and assistant
    /// previews from them.
    pub(crate) fn message_items(&mut self, id: &str) -> Result<Ordered> {
        let key = self.find(id)?;
        self.index.refresh_session(&key)?;
        let (session, requests, compactions) = self.index.timeline(&key)?;
        if !std::fs::symlink_metadata(&session.path).is_ok_and(|meta| meta.is_file()) {
            return Err(SelectionError::JournalUnavailable.into());
        }
        crate::messages::ordered(&session, &requests, &compactions, None)
    }

    fn session_detail(&mut self, key: &str) -> Result<&SessionDetail> {
        self.index.refresh_session(key)?;
        let (session, requests, compactions) = self.index.timeline(key)?;
        if !std::fs::symlink_metadata(&session.path).is_ok_and(|meta| meta.is_file()) {
            return Err(SelectionError::JournalUnavailable.into());
        }
        if self
            .details
            .get(key)
            .is_some_and(|value| value.stamp == session.stamp)
        {
            return Ok(&self.details[key]);
        }
        let (snapshot, attribution, ordered) = analyze(&session, &requests, &compactions)?;
        let receipts = snapshot.as_ref().map(Snapshot::receipts);
        let followup_at: std::collections::HashSet<i64> = ordered
            .followups
            .iter()
            .map(|(offset, _)| *offset)
            .collect();
        let prompts: Vec<_> = attribution
            .as_ref()
            .map(|a| {
                a.prompts
                    .iter()
                    .filter(|p| !followup_at.contains(&p.offset))
                    .collect()
            })
            .unwrap_or_default();

        let mut followups = Vec::new();
        let mut pending_followups = Vec::new();
        for (offset, text) in &ordered.followups {
            let next = requests.partition_point(|request| request.offset <= *offset);
            if next < requests.len() {
                followups.push(json!({ "n": next + 1, "text": text }));
            } else {
                pending_followups.push(json!({ "text": text }));
            }
        }

        let (startup, initial_estimate) =
            startup_estimate(&self.sources.codex, &session, requests.first());
        let titles = crate::titles::read(&self.sources.codex, std::slice::from_ref(&session));
        let project = self.project(session.cwd.as_deref());

        let keys: Vec<_> = requests
            .iter()
            .map(|request| request_key(&session.key, request))
            .collect();
        let mut incoming: Vec<Vec<LinkedCall>> = (0..requests.len()).map(|_| Vec::new()).collect();
        let mut initial_segment = true;
        let mut initial_model = true;
        let mut rows = Vec::with_capacity(requests.len());
        for (i, request) in requests.iter().enumerate() {
            let previous = i.checked_sub(1).map(|p| &requests[p]);
            let outputs = attribution.as_ref().and_then(|a| a.by_request.get(i));
            let change =
                detail::request_change(previous, request, outputs.map(Vec::as_slice), &compactions);
            initial_segment &= !change.compacted;
            initial_model &= !change.model_changed;
            let boundary = comparison_boundary(previous, request, &change, snapshot.as_ref(), i);
            let shape = snapshot.as_ref().and_then(|snapshot| snapshot.shape_of[i]);
            let measured = snapshot
                .as_ref()
                .and_then(|snapshot| snapshot.sums[i].as_ref());
            let sums = measured.unwrap_or(&ordered.sums[i]);
            let (startup_tokens, startup_source) = match (snapshot.as_ref(), shape) {
                (Some(snapshot), Some(shape)) => {
                    let total = snapshot.shapes[shape]
                        .iter()
                        .map(|group| group.total())
                        .sum::<i64>();
                    (Some(total), "request-shape")
                }
                _ if initial_segment && initial_model && initial_estimate.is_some() => {
                    (initial_estimate, "journal-estimate")
                }
                _ => (None, "unavailable"),
            };
            let known = sums.total().saturating_add(startup_tokens.unwrap_or(0));
            let mut context = sums.json();
            context["exact"] = json!(measured.is_some());
            context["startup"] = json!(startup_tokens);
            context["startupSource"] = json!(startup_source);
            context["shape"] = json!(shape);
            context["known"] = json!(known);
            context["remainder"] = json!(request.usage.input.saturating_sub(known));

            let window = ordered.windows[i];

            let mut issued = Vec::new();
            if let Some(calls) = attribution.as_ref().and_then(|a| a.calls_by_request.get(i)) {
                for call in calls {
                    let observed = receipts
                        .as_ref()
                        .and_then(|r| r.get(call.id.as_str()).copied());
                    let (to, state, membership) =
                        result_route(i, call.result, observed, snapshot.as_ref());
                    let value = json!({
                        "tool": call.tool.name(),
                        "description": call.tool.description,
                        "key": digest(&call.id),
                        "from": i + 1,
                        "fromKey": keys[i],
                        "argumentTokens": call.argument_tokens,
                        "resultTokens": call.estimate,
                        "value": call.estimate,
                        "to": to.map(|i| i + 1),
                        "toKey": to.map(|i| &keys[i]),
                        "state": state,
                        "resultMembership": membership,
                        "attach": call.attachments,
                    });
                    if let Some(to) = to {
                        incoming[to].push(LinkedCall {
                            id: call.id.clone(),
                            call: value.clone(),
                        });
                    }
                    issued.push(value);
                }
            }
            for output in outputs
                .into_iter()
                .flatten()
                .filter(|output| output.background)
            {
                let from = output.issuer.filter(|&from| from < i);
                incoming[i].push(LinkedCall {
                    id: output.id().to_owned(),
                    call: json!({
                        "key": digest(output.id()),
                        "background": true,
                        "tool": output.tool.name(),
                        "description": output.description(),
                        "from": from.map(|from| from + 1),
                        "fromKey": from.map(|from| &keys[from]),
                        "argumentTokens": None::<i64>,
                        "resultTokens": output.estimate,
                        "value": output.estimate,
                        "to": i + 1,
                        "toKey": keys[i],
                        "state": "linked",
                        "resultMembership": "journal-order",
                        "attach": false,
                    }),
                });
            }
            rows.push(json!({
                "n": i + 1,
                "key": keys[i],
                "at": request.at,
                "model": request.model,
                "input": request.usage.input,
                "output": request.usage.output,
                "cached": request.usage.cached,
                "window": window,
                "windowSource": window.map(|_| "journal"),
                "ctx": context,
                "delta": change.delta,
                "comparable": boundary.is_none(),
                "boundary": boundary,
                "segmentStart": change.compacted,
                "modelChanged": change.model_changed,
                "turn": prompts.partition_point(|prompt| prompt.offset < request.offset),
                "issued": issued,
                "unattributed": if boundary.is_none() && measured.is_none() { change.unattributed } else { None },
            }));
        }
        let turns: Vec<_> = prompts
            .iter()
            .enumerate()
            .map(|(i, prompt)| json!({ "n": i + 1, "prompt": prompt.preview }))
            .collect();
        let exact = snapshot
            .as_ref()
            .map_or(0, |s| s.sums.iter().flatten().count());
        let shapes: Vec<Value> = snapshot.as_ref().map_or_else(Vec::new, |snapshot| {
            snapshot.shapes.iter().map(|groups| json!(groups.iter().map(|group| json!({
                "group": group.name,
                "items": group.items.iter().map(|(name, tokens)| json!({ "name": name, "tokens": tokens })).collect::<Vec<_>>(),
            })).collect::<Vec<_>>())).collect()
        });
        let largest_rise = rows
            .iter()
            .filter_map(|row| {
                let delta = row["delta"].as_i64()?;
                (row["comparable"] == true && delta > 0).then_some((delta, row))
            })
            .max_by_key(|(delta, row)| (*delta, std::cmp::Reverse(row["n"].as_u64())));
        let value = json!({
            "version": 2,
            "id": session.key,
            "revision": revision(&session),
            "status": if requests.is_empty() { "no-usage" } else { "available" },
            "short": session.short_id(),
            "name": titles.get(&session.key).cloned().unwrap_or_else(|| session.project().to_owned()),
            "project": project,
            "client": session.client.id(),
            "model": session.model,
            "created": session.started,
            "last": session.last_request,
            "span": span(&session),
            "startup": startup,
            "membership": if session.client == Client::Gemini { "unavailable" } else if exact * 2 > requests.len() { "snapshot" } else { "journal-order" },
            "exactRequests": exact,
            "calibration": snapshot.as_ref().map(|s| s.ratio),
            "shapes": shapes,
            "requests": rows,
            "largestRise": largest_rise.map(|(delta, row)| json!({
                "delta": delta, "n": row["n"], "key": row["key"],
            })),
            "compactions": compaction_points(&requests, &compactions),
            "observedCompactions": compactions.len(),
            "turns": turns,
            "followups": followups,
            "pendingFollowups": pending_followups,
            "gaps": attribution.as_ref().map_or_else(
                || json!({ "unavailable": true }),
                |a| json!({ "unmatched": a.unmatched, "partial": a.partial, "unassignedCalls": a.unassigned_calls }),
            ),
        });
        if self.details.len() >= DETAILS_LIMIT {
            self.details.clear();
        }
        self.details.insert(
            key.to_owned(),
            SessionDetail {
                stamp: session.stamp,
                recording_key: crate::telemetry::session_key_for_recording(&session),
                value,
                ordered,
                snapshot,
                incoming,
            },
        );
        Ok(&self.details[key])
    }

    /// Resolves a session ID, rereading the journals once when the index does
    /// not know it yet, for example on a direct link to a new session.
    fn find(&mut self, id: &str) -> Result<String> {
        if id.is_empty() {
            return Err(SelectionError::SessionIdRequired.into());
        }
        match self.index.session(id) {
            Ok(session) => return Ok(session.key),
            Err(error) if error.is::<SessionLookupError>() => {}
            Err(error) => return Err(error),
        }
        self.index.refresh(&Discovery::read(
            &self.sources.home,
            &self.sources.claude,
            &self.sources.codex,
        ))?;
        Ok(self.index.session(id)?.key)
    }

    pub(crate) fn context(&mut self, id: &str, query: &HashMap<String, String>) -> Result<Value> {
        let key = self.find(id)?;
        let expected = query.get("revision").map(String::as_str);
        let cached = self.details.get(&key).is_some_and(|cached| {
            expected.is_some_and(|expected| cached.value["revision"] == expected)
        });
        let detail = if cached {
            &self.details[&key]
        } else {
            self.session_detail(&key)?
        };
        if expected.is_some_and(|expected| detail.value["revision"] != expected) {
            return Err(SelectionError::SessionChanged.into());
        }

        let rows = detail.value["requests"]
            .as_array()
            .context("missing request list")?;
        let index = if let Some(request) = query.get("request") {
            rows.iter().position(|row| row["key"] == request.as_str())
        } else {
            query
                .get("n")
                .and_then(|n| n.parse::<usize>().ok())
                .and_then(|n| n.checked_sub(1))
        };
        let index = index
            .filter(|&i| i < rows.len())
            .ok_or(SelectionError::RequestUnavailable)?;
        Ok(detail.context(index, rows))
    }

    pub(crate) fn timing(&mut self, id: &str) -> Result<Value> {
        let key = self.find(id)?;
        self.index.refresh_session(&key)?;
        let (session, requests, compactions) = self.index.timeline(&key)?;
        let mut value = crate::telemetry::session_timing(
            &self.db,
            &self.sources.home,
            &session,
            &requests,
            &compactions,
        );
        value["revision"] = json!(revision(&session));
        Ok(value)
    }

    fn reference_windows(&self) -> HashMap<String, i64> {
        let mut windows = HashMap::new();
        if let Ok((baselines, _)) = self.index.read_baselines() {
            for baseline in baselines {
                let snapshot = baseline.snapshot;
                if snapshot.client == Client::Claude
                    && let Some(window) = snapshot.capacity.filter(|&value| value > 0)
                {
                    windows.entry(snapshot.model).or_insert(window);
                }
            }
        }
        windows
    }
}

impl SessionDetail {
    fn context(&self, index: usize, rows: &[Value]) -> Value {
        let snapshot = self
            .snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.items_for(index));
        let exact = snapshot.is_some();
        let items: Vec<_> = if let Some(snapshot) = snapshot {
            snapshot.collect()
        } else {
            self.ordered.items_for(index).collect()
        };
        let row = &rows[index];
        let mut observations = HashMap::<&str, ToolSizes>::new();
        if exact {
            for item in &items {
                if let Some(id) = item.call_id.as_deref() {
                    let sizes = observations.entry(id).or_default();
                    match item.kind {
                        Kind::Call => sizes.arguments = item.tokens,
                        Kind::Result => sizes.text = add_known(sizes.text, item.tokens),
                        Kind::Attachment => sizes.attachments += 1,
                        _ => {}
                    }
                }
            }
        }
        let incoming: Vec<_> = self.incoming[index]
            .iter()
            .map(|linked| {
                let mut call = linked.call.clone();
                let observed = observations.get(linked.id.as_str());
                if let Some(sizes) = observed {
                    call["snapshotArgumentTokens"] = json!(sizes.arguments);
                    call["snapshotResultTokens"] = json!(sizes.text);
                    call["snapshotAttachments"] = json!(sizes.attachments);
                }
                call
            })
            .collect();
        json!({
            "n": row["n"],
            "key": row["key"],
            "revision": self.value["revision"],
            "membership": if exact { "snapshot" } else if self.value["membership"] == "unavailable" { "unavailable" } else { "journal-order" },
            "items": items.iter().map(|item| item.json()).collect::<Vec<_>>(),
            "incoming": incoming,
            "change": self.change(index, rows),
        })
    }

    fn change(&self, index: usize, rows: &[Value]) -> Value {
        let Some(previous) = index.checked_sub(1) else {
            return json!({ "boundary": "first-request" });
        };
        let before = &rows[previous];
        let after = &rows[index];
        let mut change = json!({
            "from": before["n"],
            "fromKey": before["key"],
            "reportedDelta": after["delta"],
            "boundary": after["boundary"],
        });
        if self.value["membership"] == "unavailable" {
            change["membership"] = json!("unavailable");
            return change;
        }
        if after["comparable"] != true {
            return change;
        }
        let startup_delta = difference(&before["ctx"]["startup"], &after["ctx"]["startup"]);
        change["startupDelta"] = json!(startup_delta);

        let exact = before["ctx"]["exact"] == true && after["ctx"]["exact"] == true;
        let ordered = before["ctx"]["exact"] == false && after["ctx"]["exact"] == false;
        let attachments = Kind::Attachment as usize;
        if let Some((added, removed)) = exact
            .then(|| self.snapshot.as_ref()?.changes(previous, index))
            .flatten()
        {
            change["membership"] = json!("snapshot");
            change["categoryDeltas"] = added.changes_from(&removed);
            change["unsizedAttachmentDelta"] = json!(
                i64::from(added.unmeasured[attachments])
                    - i64::from(removed.unmeasured[attachments])
            );
            change["added"] = added.json();
            change["removed"] = removed.json();
        } else if ordered {
            change["membership"] = json!("journal-order");
            change["categoryDeltas"] =
                self.ordered.sums[index].changes_from(&self.ordered.sums[previous]);
            change["unsizedAttachmentDelta"] = json!(
                i64::from(self.ordered.sums[index].unmeasured[attachments])
                    - i64::from(self.ordered.sums[previous].unmeasured[attachments])
            );
        } else {
            change["membership"] = json!("mixed");
        }
        if (exact || ordered)
            && before["ctx"]["startup"].is_null() == after["ctx"]["startup"].is_null()
        {
            change["unattributedDelta"] = json!(difference(
                &before["ctx"]["remainder"],
                &after["ctx"]["remainder"]
            ));
        }
        change
    }
}

pub(crate) fn tell(
    codex: &Path,
    session: &Session,
    requests: Vec<Request>,
    compactions: &[i64],
) -> Result<Story> {
    let (snapshot, attribution, ordered) = analyze(session, &requests, compactions)?;
    let (_, startup) = startup_estimate(codex, session, requests.first());
    Story::build(
        session,
        requests,
        compactions,
        &Parts {
            snapshot: snapshot.as_ref(),
            attribution: attribution.as_ref(),
            ordered: &ordered,
            startup,
        },
    )
}

/// Reads what the evidence views and the story share: exact request contents
/// where the journal holds them, tool attribution and journal-order contents.
fn analyze(
    session: &Session,
    requests: &[Request],
    compactions: &[i64],
) -> Result<(Option<Snapshot>, Option<detail::Attribution>, Ordered)> {
    let snapshot = if session.client == Client::Claude {
        crate::snapshot::collect(session, requests)
            .context("read the recorded request snapshots")?
    } else {
        None
    };
    let receipts = snapshot.as_ref().map(Snapshot::receipts);
    let mut attribution = detail::collect(session, requests, compactions).ok();
    if let (Some(snapshot), Some(receipts), Some(attribution)) =
        (&snapshot, &receipts, &mut attribution)
    {
        let mut targets = HashMap::new();
        for (issuer, calls) in attribution.calls_by_request.iter().enumerate() {
            for call in calls {
                let observed = receipts.get(call.id.as_str()).copied();
                let (target, _, _) = result_route(issuer, call.result, observed, Some(snapshot));
                targets.insert(call.id.clone(), target);
            }
        }
        attribution.reconcile_outputs(|id, journal| {
            targets.get(id).copied().unwrap_or_else(|| {
                receipts
                    .get(id)
                    .copied()
                    .or_else(|| journal.filter(|&request| !complete_membership(snapshot, request)))
            })
        });
    }
    let ordered = crate::messages::ordered(session, requests, compactions, attribution.as_ref())?;
    Ok((snapshot, attribution, ordered))
}

/// A journal estimate is tied to the initial Codex request and model.
/// Saved baselines supply reference windows separately.
fn startup_estimate(
    codex: &Path,
    session: &Session,
    first: Option<&Request>,
) -> (Value, Option<i64>) {
    let mut startup = json!({ "source": "unavailable", "groups": [] });
    if session.client != Client::Codex {
        return (startup, None);
    }
    let instructions = crate::startup::core_instructions(codex, Client::Codex);
    let Some(sample) = first.and_then(|first| {
        crate::startup::from_session(session, first, instructions.as_deref())
            .ok()
            .flatten()
    }) else {
        return (startup, None);
    };
    let groups: Vec<_> = sample
        .snapshot
        .categories
        .iter()
        .filter(|category| !category.deferred && category.tokens > 0)
        .map(|category| {
            let items: Vec<_> = category
                .sources
                .iter()
                .filter_map(|source| Some(json!({ "name": source.name, "tokens": source.tokens? })))
                .collect();
            let items = if items.is_empty() {
                vec![json!({ "name": category.name, "tokens": category.tokens })]
            } else {
                items
            };
            json!({ "group": category.name, "tokens": category.tokens, "items": items })
        })
        .collect();
    let estimate = (!groups.is_empty()).then(|| sample.snapshot.estimated());
    if estimate.is_some() {
        startup = json!({ "source": "estimate", "groups": groups });
    }
    (startup, estimate)
}

#[derive(Default)]
struct ToolSizes {
    arguments: Option<i64>,
    text: Option<i64>,
    attachments: usize,
}

fn add_known(left: Option<i64>, right: Option<i64>) -> Option<i64> {
    match (left, right) {
        (Some(left), Some(right)) => Some(left.saturating_add(right)),
        _ => left.or(right),
    }
}

fn difference(before: &Value, after: &Value) -> Option<i64> {
    Some(after.as_i64()?.saturating_sub(before.as_i64()?))
}

pub(crate) fn result_route(
    issuer: usize,
    journal: detail::ResultState,
    observed: Option<usize>,
    snapshot: Option<&Snapshot>,
) -> (Option<usize>, &'static str, Option<&'static str>) {
    if let Some(request) = observed.filter(|&request| request > issuer) {
        return (Some(request), "linked", Some("snapshot"));
    }
    match journal {
        detail::ResultState::Linked { request, .. } => {
            if snapshot.is_some_and(|snapshot| complete_membership(snapshot, request)) {
                (None, "unconfirmed", None)
            } else {
                (Some(request), "linked", Some("journal-order"))
            }
        }
        detail::ResultState::Unlinked => (None, "unlinked", None),
        detail::ResultState::Unobserved => (None, "unobserved", None),
    }
}

fn complete_membership(snapshot: &Snapshot, request: usize) -> bool {
    snapshot.sums[request]
        .as_ref()
        .is_some_and(|sums| sums.missing == 0)
}

fn comparison_boundary(
    previous: Option<&Request>,
    request: &Request,
    change: &detail::RequestChange,
    snapshot: Option<&Snapshot>,
    index: usize,
) -> Option<&'static str> {
    let Some(previous) = previous else {
        return Some("first-request");
    };
    match (change.compacted, change.model_changed) {
        (true, true) => Some("compaction-and-model-change"),
        (true, false) => Some("compaction"),
        (false, true) => Some("model-change"),
        _ if snapshot.is_some_and(|s| s.boundary_before[index]) => Some("request-source-change"),
        _ if previous.model.is_none() || previous.usage.input == 0 || previous.at > request.at => {
            Some("insufficient-baseline")
        }
        _ => None,
    }
}

pub(crate) fn digest(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.as_bytes()))
}

fn request_key(session: &str, request: &Request) -> String {
    // Native usage frames can be finalized in place by a later duplicate.
    // Offset-only samples have no such identity, so tie them to their counts.
    let offset_only = request.sample.starts_with("offset:").then_some([
        Some(request.usage.input),
        request.usage.cached,
        Some(request.usage.output),
    ]);
    digest(
        &json!([
            session,
            request.sample,
            request.at,
            request.model,
            offset_only
        ])
        .to_string(),
    )
}

fn facts_revision(session: &Session) -> String {
    format!("{}:{}", crate::facts::VERSION, revision(session))
}

fn revision(session: &Session) -> String {
    digest(&format!(
        "{}:{:?}:{}",
        session.key, session.stamp, session.offset
    ))
}

/// The period start and client chosen by `period` and `client` query values.
/// Unknown values fall back to seven days and every client.
fn period_filter(query: &HashMap<String, String>, now: i64) -> (Option<i64>, Option<Client>) {
    let days = match query.get("period").map(String::as_str) {
        Some("24h") => Some(1),
        Some("30d") => Some(30),
        Some("all") => None,
        _ => Some(7),
    };
    let client = query
        .get("client")
        .and_then(|client| Client::parse_id(client));
    (days.map(|days| now - days * DAY_MS), client)
}

fn recording_status(
    recorded: &Result<std::collections::HashSet<String>>,
    key: &str,
) -> &'static str {
    match recorded {
        Ok(ids) if ids.contains(key) => "recorded",
        Ok(_) => "journal-only",
        Err(_) => "unavailable",
    }
}

fn cache_share(session: &Session) -> Option<f64> {
    (session.input_with_cache_counts > 0)
        .then(|| session.cached as f64 / session.input_with_cache_counts as f64)
}

fn span(session: &Session) -> Option<i64> {
    Some(session.ended? - session.started?).filter(|span| *span >= 0)
}

/// Numbers of the last request before each compaction that has requests on
/// both sides.
fn compaction_points(requests: &[Request], compactions: &[i64]) -> Vec<usize> {
    let mut points: Vec<usize> = compactions
        .iter()
        .map(|marker| requests.partition_point(|request| request.offset < *marker))
        .filter(|after| *after > 0 && *after < requests.len())
        .collect();
    points.dedup();
    points
}

/// Keeps the largest input in each bucket so a sparkline still shows peaks.
fn downsample(inputs: &[i64], points: usize) -> Vec<i64> {
    if inputs.len() <= points {
        return inputs.to_vec();
    }
    (0..points)
        .map(|bucket| {
            let start = bucket * inputs.len() / points;
            let end = ((bucket + 1) * inputs.len() / points).max(start + 1);
            inputs[start..end].iter().copied().max().unwrap_or(0)
        })
        .collect()
}

fn parse_query(query: &str) -> HashMap<String, String> {
    query
        .split('&')
        .filter_map(|pair| {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            (!key.is_empty()).then(|| (decode(key), decode(value)))
        })
        .collect()
}

fn decode(value: &str) -> String {
    let hex = |byte: u8| (byte as char).to_digit(16).map(|digit| digit as u8);
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let escaped = (bytes[i] == b'%')
            .then(|| Some(hex(*bytes.get(i + 1)?)? << 4 | hex(*bytes.get(i + 2)?)?))
            .flatten();
        match (bytes[i], escaped) {
            (_, Some(byte)) => {
                decoded.push(byte);
                i += 2;
            }
            (b'+', None) => decoded.push(b' '),
            (byte, None) => decoded.push(byte),
        }
        i += 1;
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dashboard_policy_limits_scripts_and_disallows_framing() {
        let response = reply(200, "text/html", page("Sessions", "sessions"));
        let directives: Vec<&str> = response
            .headers()
            .iter()
            .find(|header| header.field.equiv("Content-Security-Policy"))
            .unwrap()
            .value
            .as_str()
            .split(';')
            .map(str::trim)
            .collect();
        for directive in [
            "default-src 'none'",
            "script-src 'self'",
            "img-src 'self' data:",
            "connect-src 'self'",
            "frame-ancestors 'none'",
            "base-uri 'none'",
        ] {
            assert!(directives.contains(&directive), "{directives:?}");
        }
    }

    #[test]
    fn query_values_are_percent_decoded() {
        let query = parse_query("id=claude%3Aabc&period=7d&x=a+b&bad=%zz");
        assert_eq!(query["id"], "claude:abc");
        assert_eq!(query["period"], "7d");
        assert_eq!(query["x"], "a b");
        assert_eq!(query["bad"], "%zz");
    }

    #[test]
    fn downsampling_keeps_each_bucket_peak() {
        let inputs: Vec<i64> = (0..100).map(|i| if i == 37 { 1_000 } else { i }).collect();
        let sampled = downsample(&inputs, 10);
        assert_eq!(sampled.len(), 10);
        assert!(sampled.contains(&1_000));
        assert_eq!(downsample(&[1, 2], 10), vec![1, 2]);
    }
}
