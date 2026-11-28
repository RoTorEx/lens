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
use tiny_http::{Header, Method, Request as HttpRequest, Response, Server, StatusCode};

use crate::detail;
use crate::index::{Index, Request, Session};
use crate::journal::{Client, Discovery};
use crate::tui::reader::visible_project;

const PORT: u16 = 7341;
const DAY_MS: i64 = 86_400_000;
const GROWTH_POINTS: usize = 48;

const TOKENS_CSS: &str = include_str!("../design/dashboard/tokens.css");
const COMPONENTS_CSS: &str = include_str!("../design/dashboard/components.css");
const LENS_JS: &str = include_str!("../design/dashboard/lens.js");

pub struct Sources {
    pub home: PathBuf,
    pub claude: PathBuf,
    pub codex: PathBuf,
}

pub fn run(db: &Path, sources: Sources, out: &mut dyn Write) -> Result<()> {
    let index = Index::open(db)?;
    let listener = TcpListener::bind(("127.0.0.1", PORT))
        .or_else(|_| TcpListener::bind(("127.0.0.1", 0)))
        .context("open a local port for the dashboard")?;
    let port = listener.local_addr()?.port();
    let server = Server::from_listener(listener, None).map_err(anyhow::Error::from_boxed)?;
    writeln!(out, "Lens dashboard: http://127.0.0.1:{port}/")?;
    writeln!(
        out,
        "Serving local sessions on loopback. Press Ctrl+C to stop."
    )?;
    out.flush()?;
    let mut app = App {
        index,
        db: db.to_owned(),
        sources,
        port,
        projects: HashMap::new(),
        details: HashMap::new(),
        contexts: HashMap::new(),
    };
    for request in server.incoming_requests() {
        let response = app.route(&request);
        let _ = request.respond(response);
    }
    Ok(())
}

struct App {
    index: Index,
    db: PathBuf,
    sources: Sources,
    port: u16,
    projects: HashMap<String, String>,
    details: HashMap<String, (crate::journal::FileStamp, Value)>,
    contexts: HashMap<String, (crate::journal::FileStamp, std::rc::Rc<Computed>)>,
}

type Computed = (crate::messages::Ordered, Option<crate::snapshot::Snapshot>);

type Reply = Response<Cursor<Vec<u8>>>;

fn reply(status: u16, content_type: &str, body: impl Into<Vec<u8>>) -> Reply {
    let header = |name: &str, value: &str| Header::from_bytes(name, value).expect("static header");
    Response::from_data(body.into())
        .with_status_code(StatusCode(status))
        .with_header(header("Content-Type", content_type))
        .with_header(header("Cache-Control", "no-store"))
        .with_header(header("X-Content-Type-Options", "nosniff"))
        .with_header(header("Referrer-Policy", "no-referrer"))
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
         <div id=\"app\"></div>\n  <script src=\"/assets/lens.js\"></script>\n  \
         <script>Lens.{call}(document.getElementById('app'));</script>\n</body>\n</html>\n"
    )
}

impl App {
    fn route(&mut self, request: &HttpRequest) -> Reply {
        let host = request
            .headers()
            .iter()
            .find(|header| header.field.equiv("Host"))
            .map(|header| header.value.as_str().to_owned());
        let allowed = [
            format!("127.0.0.1:{}", self.port),
            format!("localhost:{}", self.port),
        ];
        if !host.is_some_and(|host| allowed.contains(&host)) {
            return reply(403, "text/plain; charset=utf-8", "Forbidden host\n");
        }
        if *request.method() != Method::Get {
            return reply(405, "text/plain; charset=utf-8", "Method not allowed\n");
        }
        let (path, query) = request.url().split_once('?').unwrap_or((request.url(), ""));
        let query = parse_query(query);
        match path {
            "/" | "/sessions.html" => reply(
                200,
                "text/html; charset=utf-8",
                page("Sessions", "sessions"),
            ),
            "/session.html" => reply(200, "text/html; charset=utf-8", page("Session", "session")),
            "/assets/tokens.css" => reply(200, "text/css; charset=utf-8", TOKENS_CSS),
            "/assets/components.css" => reply(200, "text/css; charset=utf-8", COMPONENTS_CSS),
            "/assets/lens.js" => reply(200, "text/javascript; charset=utf-8", LENS_JS),
            "/api/sessions" => self.api(|app| app.sessions(&query)),
            "/api/context" => self.api(|app| {
                let id = query.get("id").map(String::as_str).unwrap_or_default();
                let n = query.get("n").and_then(|n| n.parse().ok()).unwrap_or(0);
                app.context(id, n)
            }),
            "/api/session" => self.api(|app| {
                let id = query.get("id").map(String::as_str).unwrap_or_default();
                app.session(id)
            }),
            _ => reply(404, "text/plain; charset=utf-8", "Not found\n"),
        }
    }

    fn api(&mut self, build: impl FnOnce(&mut Self) -> Result<Value>) -> Reply {
        match build(self) {
            Ok(value) => json_reply(200, &value),
            Err(error) => json_reply(500, &json!({ "error": format!("{error:#}") })),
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

    fn sessions(&mut self, query: &HashMap<String, String>) -> Result<Value> {
        let discovery = Discovery::read(&self.sources.claude, &self.sources.codex);
        let refresh = self.index.refresh(&discovery)?;
        let now = Utc::now().timestamp_millis();
        let days = match query.get("period").map(String::as_str) {
            Some("24h") => Some(1),
            Some("30d") => Some(30),
            Some("all") => None,
            _ => Some(7),
        };
        let cutoff = days.map(|days| now - days * DAY_MS);
        let client = match query.get("client").map(String::as_str) {
            Some("claude") => Some(Client::Claude),
            Some("codex") => Some(Client::Codex),
            _ => None,
        };
        let overview = self.index.overview(cutoff, client, true)?;
        let series = self.index.input_series(cutoff, client)?;
        let titles = crate::titles::read(&self.sources.codex, &overview.sessions);
        let recorded = recorded_sessions(&self.db);
        let mut sessions = Vec::with_capacity(overview.sessions.len());
        for session in &overview.sessions {
            let inputs = series
                .get(&session.key)
                .map(Vec::as_slice)
                .unwrap_or_default();
            let peak_request = inputs
                .iter()
                .enumerate()
                .max_by_key(|(i, input)| (**input, std::cmp::Reverse(*i)))
                .map(|(i, _)| i + 1);
            let project = self.project(session.cwd.as_deref());
            sessions.push(json!({
                "id": session.key,
                "short": session.short_id(),
                "name": titles.get(&session.key).cloned().unwrap_or_else(|| session.project().to_owned()),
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
                "recorded": recorded.contains(&(session.client.id().to_owned(), session.native_id().to_owned())),
            }));
        }
        Ok(json!({
            "now": now,
            "sessions": sessions,
            "empty": overview.empty,
            "unreadable": refresh.unreadable,
            "roots": discovery.roots_found,
        }))
    }

    fn session(&mut self, id: &str) -> Result<Value> {
        anyhow::ensure!(!id.is_empty(), "a session ID is required");
        let key = self.find(id)?;
        self.index.refresh_session(&key)?;
        let (session, requests, compactions) = self.index.timeline(&key)?;
        if let Some((stamp, value)) = self.details.get(&key)
            && *stamp == session.stamp
        {
            let mut value = value.clone();
            value["now"] = json!(Utc::now().timestamp_millis());
            return Ok(value);
        }
        let attribution = detail::collect(&session, &requests, &compactions).ok();
        let ordered =
            crate::messages::ordered(&session, &requests, &compactions, attribution.as_ref())?;
        // Follow-ups stay inside the running iteration; only prompts that
        // start a turn begin one.
        let followup_at: std::collections::HashSet<i64> = ordered
            .followups
            .iter()
            .map(|(offset, _)| *offset)
            .collect();
        let prompts: Vec<&crate::detail::Prompt> = attribution
            .as_ref()
            .map(|a| {
                a.prompts
                    .iter()
                    .filter(|p| !followup_at.contains(&p.offset))
                    .collect()
            })
            .unwrap_or_default();
        let followups: Vec<Value> = ordered
            .followups
            .iter()
            .map(|(offset, text)| {
                let n = (requests.partition_point(|r| r.offset <= *offset) + 1)
                    .min(requests.len().max(1));
                json!({ "n": n, "text": text })
            })
            .collect();
        let snapshot = if session.client == Client::Claude {
            crate::snapshot::collect(&session, &requests).ok().flatten()
        } else {
            None
        };
        let ctx = |i: usize| match snapshot.as_ref().and_then(|s| s.sums[i].as_ref()) {
            Some(sums) => {
                let shape = snapshot.as_ref().and_then(|s| s.shape_of[i]);
                let startup = shape.map(|k| {
                    snapshot
                        .as_ref()
                        .map_or(0, |s| s.shapes[k].iter().map(|g| g.total()).sum::<i64>())
                });
                let mut value = sums.json();
                value["exact"] = json!(true);
                value["startup"] = json!(startup);
                value["shape"] = json!(shape);
                value
            }
            None => {
                let mut value = ordered.sums[i].json();
                value["exact"] = json!(false);
                value["startup"] = Value::Null;
                value
            }
        };
        let titles = crate::titles::read(&self.sources.codex, std::slice::from_ref(&session));
        let project = self.project(session.cwd.as_deref());
        let epoch = |offset: i64| compactions.partition_point(|marker| *marker <= offset);

        let mut rows = Vec::with_capacity(requests.len());
        for (i, request) in requests.iter().enumerate() {
            let previous = i.checked_sub(1).map(|p| &requests[p]);
            let outputs = attribution.as_ref().and_then(|a| a.by_request.get(i));
            let change =
                detail::request_change(previous, request, outputs.map(Vec::as_slice), &compactions);
            let issued = attribution
                .as_ref()
                .and_then(|a| a.calls_by_request.get(i))
                .map_or_else(Vec::new, |calls| {
                    calls
                        .iter()
                        .map(|call| {
                            let (to, state) = match call.result {
                                detail::ResultState::Linked { request, .. } => {
                                    (Some(request + 1), "linked")
                                }
                                detail::ResultState::Unlinked => (None, "unlinked"),
                                detail::ResultState::Unobserved => (None, "unobserved"),
                            };
                            json!({
                                "tool": call.tool.name(),
                                "description": call.tool.description,
                                "value": call.estimate,
                                "to": to,
                                "state": state,
                                "attach": call.attachments,
                            })
                        })
                        .collect()
                });
            rows.push(json!({
                "n": i + 1,
                "at": request.at,
                "model": request.model,
                "input": request.usage.input,
                "output": request.usage.output,
                "cached": request.usage.cached,
                "window": ordered.windows.get(i).copied().flatten(),
                "ctx": ctx(i),
                "delta": change.delta,
                "comparable": previous.is_some_and(|p| detail::comparable_rise(p, request, &compactions).is_some()),
                "segmentStart": previous.is_some_and(|p| epoch(p.offset) != epoch(request.offset)),
                "modelChanged": change.model_changed,
                "turn": prompts.partition_point(|prompt| prompt.offset < request.offset),
                "issued": issued,
                "unattributed": change.unattributed,
            }));
        }
        let turns: Vec<_> = prompts
            .iter()
            .enumerate()
            .map(|(i, prompt)| json!({ "n": i + 1, "prompt": prompt.preview }))
            .collect();
        let (mut startup, capacity) = self.startup(&session, requests.first());
        let exact = snapshot
            .as_ref()
            .map_or(0, |s| s.sums.iter().filter(|sums| sums.is_some()).count());
        let shapes: Vec<Value> = snapshot.as_ref().map_or_else(Vec::new, |s| {
            s.shapes
                .iter()
                .map(|groups| {
                    json!(groups.iter().map(|g| json!({
                        "group": g.name,
                        "items": g.items.iter().map(|(name, tokens)| json!({ "name": name, "tokens": tokens })).collect::<Vec<_>>(),
                    })).collect::<Vec<_>>())
                })
                .collect()
        });
        if let Some(last) = shapes.last() {
            startup = json!({ "source": "request", "groups": last });
        }
        let value = json!({
            "now": Utc::now().timestamp_millis(),
            "version": 2,
            "id": session.key,
            "short": session.short_id(),
            "name": titles.get(&session.key).cloned().unwrap_or_else(|| session.project().to_owned()),
            "project": project,
            "client": session.client.id(),
            "model": session.model,
            "created": session.started,
            "last": session.last_request.or(session.ended),
            "span": span(&session),
            "recorded": recorded_sessions(&self.db).contains(&(session.client.id().to_owned(), session.native_id().to_owned())),
            "capacity": capacity,
            "startup": startup,
            "membership": if exact * 2 > requests.len() { "snapshot" } else { "journal-order" },
            "exactRequests": exact,
            "calibration": snapshot.as_ref().map(|s| s.ratio),
            "shapes": shapes,
            "requests": rows,
            "compactions": compaction_points(&requests, &compactions),
            "turns": turns,
            "followups": followups,
                        "gaps": attribution.as_ref().map_or_else(
                || json!({ "unavailable": true }),
                |a| json!({ "unmatched": a.unmatched, "partial": a.partial, "unassignedCalls": a.unassigned_calls }),
            ),
        });
        self.details
            .insert(key.clone(), (session.stamp, value.clone()));
        if self.contexts.len() >= 3 {
            self.contexts.clear();
        }
        self.contexts
            .insert(key, (session.stamp, std::rc::Rc::new((ordered, snapshot))));
        Ok(value)
    }

    /// Resolves a session ID, rereading the journals once when the index does
    /// not know it yet, for example on a direct link to a new session.
    fn find(&mut self, id: &str) -> Result<String> {
        if let Ok(session) = self.index.session(id) {
            return Ok(session.key);
        }
        self.index
            .refresh(&Discovery::read(&self.sources.claude, &self.sources.codex))?;
        Ok(self.index.session(id)?.key)
    }

    fn context(&mut self, id: &str, n: usize) -> Result<Value> {
        let key = self.find(id)?;
        if !self.contexts.contains_key(&key) {
            self.details.remove(&key);
            self.session(&key)?;
        }
        let (_, computed) = self
            .contexts
            .get(&key)
            .context("the session context is unavailable")?;
        let (ordered, snapshot) = computed.as_ref();
        let request = n.checked_sub(1).context("request numbers start at 1")?;
        let items: Vec<Value> = match snapshot.as_ref().and_then(|s| s.items_for(request)) {
            Some(items) => items.map(crate::messages::Item::json).collect(),
            None => ordered
                .items_for(request)
                .map(crate::messages::Item::json)
                .collect(),
        };
        Ok(json!({ "n": n, "items": items }))
    }

    /// Startup categories and a context window to show with them. Codex
    /// categories are estimated from the journal; Claude categories and the
    /// window come from the newest saved baseline of the same model, which is
    /// a reference rather than a measurement of this session.
    fn startup(&self, session: &Session, first: Option<&Request>) -> (Value, Value) {
        let groups = |categories: &[crate::startup::Category]| {
            categories
                .iter()
                .filter(|category| !category.deferred && category.tokens > 0)
                .map(|category| {
                    let items: Vec<_> = category
                        .sources
                        .iter()
                        .filter_map(|source| {
                            Some(json!({ "name": source.name, "tokens": source.tokens? }))
                        })
                        .collect();
                    let items = if items.is_empty() {
                        vec![json!({ "name": category.name, "tokens": category.tokens })]
                    } else {
                        items
                    };
                    json!({ "group": category.name, "tokens": category.tokens, "items": items })
                })
                .collect::<Vec<_>>()
        };
        match session.client {
            Client::Codex => {
                let instructions =
                    crate::startup::core_instructions(&self.sources.codex, Client::Codex);
                let sample = first.and_then(|first| {
                    crate::startup::from_session(session, first, instructions.as_deref())
                        .ok()
                        .flatten()
                });
                let startup = sample.map_or_else(
                    || json!({ "source": "first-request", "groups": [] }),
                    |sample| json!({ "source": "estimate", "groups": groups(&sample.snapshot.categories) }),
                );
                (startup, Value::Null)
            }
            Client::Claude => {
                let baseline = self.index.read_baselines().ok().and_then(|(baselines, _)| {
                    baselines.into_iter().find(|baseline| {
                        baseline.snapshot.client == Client::Claude
                            && Some(baseline.snapshot.model.as_str()) == session.model.as_deref()
                    })
                });
                match baseline {
                    Some(baseline) => (
                        json!({ "source": "baseline", "groups": groups(&baseline.snapshot.categories) }),
                        baseline.snapshot.capacity.map_or(
                            Value::Null,
                            |tokens| json!({ "tokens": tokens, "source": "baseline" }),
                        ),
                    ),
                    None => (
                        json!({ "source": "first-request", "groups": [] }),
                        Value::Null,
                    ),
                }
            }
        }
    }
}

/// Client and native ID of every session that a Lens recording observed.
fn recorded_sessions(db: &Path) -> std::collections::HashSet<(String, String)> {
    let mut path = db.as_os_str().to_owned();
    path.push(".time");
    let Ok(conn) =
        rusqlite::Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
    else {
        return Default::default();
    };
    let query = "SELECT r.client, r.native_session FROM time_runs r WHERE r.native_session IS NOT NULL
                 UNION SELECT r.client, e.session FROM time_events e JOIN time_runs r ON r.id = e.run
                  WHERE e.session IS NOT NULL";
    let Ok(mut stmt) = conn.prepare(query) else {
        return Default::default();
    };
    stmt.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })
    .map(|rows| rows.filter_map(Result::ok).collect())
    .unwrap_or_default()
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
