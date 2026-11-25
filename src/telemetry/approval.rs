use std::collections::HashSet;
use std::io::{self, Read, Write};
use std::path::Path;
use std::process::Child;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result};
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::store::Store;
use super::{native_id, now};

// The relay still forwards frames exceeding this inspection budget unchanged.
const MAX_FRAME: usize = 8 * 1024 * 1024;
const MAX_PENDING_WRITES: usize = 512;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Protocol {
    Codex,
    Claude,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Resolution {
    Allowed,
    Denied,
    Cancelled,
    Replied,
    Resolved,
    Ended,
}

impl Resolution {
    pub(super) fn key(self) -> &'static str {
        match self {
            Self::Allowed => "allow",
            Self::Denied => "deny",
            Self::Cancelled => "cancel",
            Self::Replied => "reply",
            Self::Resolved => "resolve",
            Self::Ended => "end",
        }
    }

    pub(super) fn parse(value: &str) -> Self {
        match value {
            "allow" => Self::Allowed,
            "deny" => Self::Denied,
            "cancel" => Self::Cancelled,
            "reply" => Self::Replied,
            "resolve" => Self::Resolved,
            _ => Self::Ended,
        }
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Allowed => "allowed",
            Self::Denied => "denied",
            Self::Cancelled => "cancelled",
            Self::Replied => "host replied",
            Self::Resolved => "resolved by client",
            Self::Ended => "launch ended before reply",
        }
    }

    pub(super) fn host_replied(self) -> bool {
        matches!(
            self,
            Self::Allowed | Self::Denied | Self::Cancelled | Self::Replied
        )
    }
}

pub(super) struct Approval {
    pub run: i64,
    pub session: String,
    pub start: i64,
    pub native_start: bool,
    pub end: Option<i64>,
    pub resolution: Option<Resolution>,
}

pub(super) struct Observer {
    store: Store,
    run: i64,
    protocol: Protocol,
}

enum Observation {
    Session(String),
    Start {
        request: String,
        session: String,
        at: i64,
        native: bool,
    },
    End {
        request: String,
        at: i64,
        resolution: Resolution,
    },
}

struct Decoder {
    protocol: Protocol,
    claude_session: Option<String>,
    sessions: HashSet<String>,
}

impl Observer {
    pub(super) fn open(db: &Path, run: i64, protocol: Protocol) -> Result<Self> {
        let store = Store::open(db)?;
        store.enable_approval_stream(run)?;
        Ok(Self {
            store,
            run,
            protocol,
        })
    }

    fn save(&self, event: Observation) -> Result<()> {
        match event {
            Observation::Session(session) => self.store.link_stream_session(self.run, &session),
            Observation::Start {
                request,
                session,
                at,
                native,
            } => self
                .store
                .start_approval(self.run, &request, &session, at, native),
            Observation::End {
                request,
                at,
                resolution,
            } => self
                .store
                .resolve_approval(self.run, &request, resolution, at),
        }
    }

    fn save_queued(
        &self,
        events: mpsc::Receiver<Observation>,
        stop: &AtomicBool,
        incomplete: &AtomicBool,
    ) -> bool {
        let mut reported = false;
        loop {
            if incomplete.load(Ordering::Relaxed) && !reported {
                reported = self.store.reject_batch(self.run).is_ok();
            }
            let next = if stop.load(Ordering::Acquire) {
                events.try_recv().ok()
            } else {
                match events.recv_timeout(Duration::from_millis(100)) {
                    Ok(event) => Some(event),
                    Err(mpsc::RecvTimeoutError::Timeout) => continue,
                    Err(mpsc::RecvTimeoutError::Disconnected) => None,
                }
            };
            let Some(event) = next else { break };
            if self.save(event).is_err() {
                incomplete.store(true, Ordering::Relaxed);
            }
        }
        !incomplete.load(Ordering::Relaxed) || reported || self.store.reject_batch(self.run).is_ok()
    }
}

impl Decoder {
    fn new(protocol: Protocol) -> Self {
        Self {
            protocol,
            claude_session: None,
            sessions: HashSet::new(),
        }
    }

    fn decode(
        &mut self,
        frame: &[u8],
        from_client: bool,
        seen: i64,
        mut emit: impl FnMut(Observation),
    ) {
        let Ok(frame) = serde_json::from_slice::<Value>(frame) else {
            return;
        };
        if from_client {
            self.observe_client(&frame, seen, emit);
        } else if let Some(observation) = self.observe_host(&frame, seen) {
            emit(observation);
        }
    }

    fn observe_client(&mut self, frame: &Value, seen: i64, mut emit: impl FnMut(Observation)) {
        let observation = match self.protocol {
            Protocol::Codex => {
                let params = &frame["params"];
                let session = params["threadId"].as_str().and_then(native_id);
                match frame["method"].as_str() {
                    Some("thread/started") => {
                        self.link_session(params["thread"]["id"].as_str().and_then(native_id))
                    }
                    Some("turn/started") => self.link_session(session),
                    Some(
                        "item/commandExecution/requestApproval"
                        | "item/fileChange/requestApproval"
                        | "item/permissions/requestApproval",
                    ) => start(&frame["id"], session, params["startedAtMs"].as_i64(), seen),
                    Some("serverRequest/resolved") => {
                        resolve(&params["requestId"], Resolution::Resolved, seen)
                    }
                    _ => None,
                }
            }
            Protocol::Claude => {
                if let Some(session) = frame["session_id"].as_str().and_then(native_id) {
                    if self.claude_session.as_deref() != Some(session.as_str())
                        && let Some(link) = self.link_session(Some(session.clone()))
                    {
                        emit(link);
                    }
                    self.claude_session = Some(session);
                }
                match frame["type"].as_str() {
                    Some("control_request")
                        if frame["request"]["subtype"].as_str() == Some("can_use_tool") =>
                    {
                        start(
                            &frame["request_id"],
                            self.claude_session.clone(),
                            None,
                            seen,
                        )
                    }
                    Some("control_cancel_request") => {
                        resolve(&frame["request_id"], Resolution::Resolved, seen)
                    }
                    _ => None,
                }
            }
        };
        if let Some(observation) = observation {
            emit(observation);
        }
    }

    fn link_session(&mut self, session: Option<String>) -> Option<Observation> {
        let session = session?;
        self.sessions
            .insert(session.clone())
            .then_some(Observation::Session(session))
    }

    fn observe_host(&self, frame: &Value, seen: i64) -> Option<Observation> {
        match self.protocol {
            Protocol::Codex
                if frame.get("method").is_none()
                    && (frame.get("result").is_some() || frame.get("error").is_some()) =>
            {
                let decision = &frame["result"]["decision"];
                let resolution = match decision.as_str() {
                    Some("accept" | "acceptForSession") => Resolution::Allowed,
                    Some("decline") => Resolution::Denied,
                    Some("cancel") => Resolution::Cancelled,
                    _ if decision.get("acceptWithExecpolicyAmendment").is_some() => {
                        Resolution::Allowed
                    }
                    _ => Resolution::Replied,
                };
                resolve(&frame["id"], resolution, seen)
            }
            Protocol::Claude if frame["type"].as_str() == Some("control_response") => {
                let response = &frame["response"];
                let resolution = match response["response"]["behavior"].as_str() {
                    Some("allow") => Resolution::Allowed,
                    Some("deny") => Resolution::Denied,
                    _ => Resolution::Replied,
                };
                resolve(&response["request_id"], resolution, seen)
            }
            _ => None,
        }
    }
}

fn start(
    id: &Value,
    session: Option<String>,
    native_start: Option<i64>,
    seen: i64,
) -> Option<Observation> {
    let native = native_start.filter(|start| *start > 0 && *start <= seen);
    Some(Observation::Start {
        request: request_key(id)?,
        session: session?,
        at: native.unwrap_or(seen),
        native: native.is_some(),
    })
}

fn resolve(id: &Value, resolution: Resolution, at: i64) -> Option<Observation> {
    Some(Observation::End {
        request: request_key(id)?,
        at,
        resolution,
    })
}

fn request_key(id: &Value) -> Option<String> {
    // Hash the JSON scalar to preserve its type and avoid retaining opaque IDs
    // supplied by either endpoint.
    (id.as_str()
        .is_some_and(|value| !value.is_empty() && value.len() <= 160)
        || id.is_i64()
        || id.is_u64())
    .then(|| format!("{:x}", Sha256::digest(id.to_string().as_bytes())))
}

pub(super) struct Relay {
    output: mpsc::Receiver<io::Result<()>>,
    saved: mpsc::Receiver<bool>,
    stop: Arc<AtomicBool>,
}

impl Relay {
    pub(super) fn finish(self) -> bool {
        let copied = matches!(self.output.recv_timeout(Duration::from_secs(2)), Ok(Ok(())));
        self.stop.store(true, Ordering::Release);
        let saved = matches!(self.saved.recv_timeout(Duration::from_secs(2)), Ok(true));
        copied && saved
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

pub(super) fn relay(child: &mut Child, observer: Observer) -> Result<Relay> {
    let mut input = child.stdin.take().context("open client input pipe")?;
    let mut output = child.stdout.take().context("open client output pipe")?;
    let protocol = observer.protocol;
    let (events, queue) = mpsc::sync_channel(MAX_PENDING_WRITES);
    let incomplete = Arc::new(AtomicBool::new(false));
    let stop = Arc::new(AtomicBool::new(false));
    let stop_worker = Arc::clone(&stop);
    let worker_coverage = Arc::clone(&incomplete);
    let (flush, saved) = mpsc::channel();
    thread::Builder::new()
        .name("lens-approval-storage".into())
        .spawn(move || {
            let ok = observer.save_queued(queue, &stop_worker, &worker_coverage);
            let _ = flush.send(ok);
        })?;
    let from_host = inspect(protocol, false, events.clone(), Arc::clone(&incomplete));
    let from_client = inspect(protocol, true, events, incomplete);
    thread::Builder::new()
        .name("lens-approval-input".into())
        .spawn(move || {
            let _ = forward(&mut io::stdin().lock(), &mut input, false, from_host);
        })?;
    let (done, received) = mpsc::channel();
    thread::Builder::new()
        .name("lens-approval-output".into())
        .spawn(move || {
            let result = forward(&mut output, &mut io::stdout().lock(), true, from_client);
            let _ = done.send(result);
        })?;
    Ok(Relay {
        output: received,
        saved,
        stop,
    })
}

fn inspect(
    protocol: Protocol,
    from_client: bool,
    events: mpsc::SyncSender<Observation>,
    incomplete: Arc<AtomicBool>,
) -> impl FnMut(Option<&[u8]>, i64) {
    let mut decoder = Decoder::new(protocol);
    move |frame, received| {
        if let Some(frame) = frame {
            decoder.decode(frame, from_client, received, |event| {
                if events.try_send(event).is_err() {
                    incomplete.store(true, Ordering::Relaxed);
                }
            });
        } else {
            incomplete.store(true, Ordering::Relaxed);
        }
    }
}

fn forward(
    reader: &mut impl Read,
    writer: &mut impl Write,
    from_client: bool,
    mut inspect: impl FnMut(Option<&[u8]>, i64),
) -> io::Result<()> {
    let mut chunk = [0; 8192];
    let mut frame = Some(Vec::new());
    loop {
        let size = match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(size) => size,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        let received = now();
        if !from_client {
            // A reply written to a closed client pipe never reached the client.
            writer.write_all(&chunk[..size])?;
            writer.flush()?;
        }
        for part in chunk[..size].split_inclusive(|b| *b == b'\n') {
            if let Some(line) = frame.as_mut() {
                if line.len() + part.len() <= MAX_FRAME {
                    line.extend_from_slice(part);
                } else {
                    frame = None;
                }
            }
            if part.ends_with(b"\n") {
                // Client requests are queued before forwarding so a prompt
                // host reply cannot outrun its request.
                inspect(frame.as_deref(), received);
                if let Some(line) = frame.as_mut() {
                    line.clear();
                } else {
                    frame = Some(Vec::new());
                }
            }
        }
        if from_client {
            writer.write_all(&chunk[..size])?;
            writer.flush()?;
        }
    }
    if frame.is_none() {
        inspect(None, now());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::journal::Client;
    use serde_json::json;
    use std::io::Cursor;

    const SESSION: &str = "01a21205-98dd-7ec3-a602-799549906d41";
    const OTHER: &str = "a1b4e7f1-a069-4933-b65c-6326ec150847";

    struct Tap {
        observer: Observer,
        decoder: Decoder,
    }

    impl Tap {
        fn open(path: &Path, run: i64, protocol: Protocol) -> Result<Self> {
            Ok(Self {
                observer: Observer::open(path, run, protocol)?,
                decoder: Decoder::new(protocol),
            })
        }

        fn decode(&mut self, frame: &[u8], from_client: bool) {
            let observer = &self.observer;
            self.decoder.decode(frame, from_client, now(), |event| {
                observer.save(event).unwrap();
            });
        }
    }

    fn observe(tap: &mut Tap, frame: Value, from_client: bool) {
        tap.decode(frame.to_string().as_bytes(), from_client);
    }

    #[test]
    fn codex_uses_native_start_and_keeps_the_host_reply() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("index.sqlite3");
        let store = Store::open(&path)?;
        let run = store.start_recording(Client::Codex, None, None, None, None, true)?;
        let mut tap = Tap::open(&path, run, Protocol::Codex)?;
        observe(
            &mut tap,
            json!({"method":"thread/started", "params":{"thread":{"id": SESSION}}}),
            true,
        );
        assert_eq!(store.session_recordings(Client::Codex, SESSION)?.len(), 1);
        assert!(store.session_recordings(Client::Codex, OTHER)?.is_empty());
        let start = now() - 2_345;
        let request = json!({
            "id": 7,
            "method": "item/commandExecution/requestApproval",
            "params": {
                "threadId": SESSION, "startedAtMs": start,
                "command": "PRIVATE_COMMAND_CANARY"
            },
        });
        observe(&mut tap, request.clone(), true);
        observe(&mut tap, request, true);
        assert_eq!(store.recording(run)?.pending_approvals, 1);
        assert_eq!(store.recording_sessions(run)?, [SESSION]);

        observe(
            &mut tap,
            json!({"id":"7","result":{"decision":"decline"}}),
            false,
        );
        assert_eq!(store.recording(run)?.pending_approvals, 1);
        let reply_at = now();
        let resolved = json!({
            "method":"serverRequest/resolved","params":{"requestId":7,"threadId":SESSION}
        });
        // The child can acknowledge a reply before the input relay queues it.
        tap.decoder.decode(
            resolved.to_string().as_bytes(),
            true,
            reply_at + 1,
            |event| tap.observer.save(event).unwrap(),
        );
        tap.decoder.decode(
            b"{\"id\":7,\"result\":{\"decision\":\"accept\"}}",
            false,
            reply_at,
            |event| tap.observer.save(event).unwrap(),
        );
        let timings = store.session_approvals(Client::Codex, SESSION)?;
        assert_eq!(store.recording(run)?.pending_approvals, 0);
        assert_eq!(timings.len(), 1);
        assert_eq!(timings[0].start, start);
        assert!(timings[0].native_start);
        assert_eq!(timings[0].resolution, Some(Resolution::Allowed));
        assert_eq!(timings[0].end, Some(reply_at));
        assert!(timings[0].end.unwrap() >= start + 2_345);
        assert!(store.session_approvals(Client::Codex, OTHER)?.is_empty());
        let bytes = std::fs::read(path.with_extension("sqlite3.time"))?;
        assert!(
            !bytes
                .windows(b"PRIVATE_COMMAND_CANARY".len())
                .any(|bytes| bytes == b"PRIVATE_COMMAND_CANARY")
        );
        Ok(())
    }

    #[test]
    fn claude_uses_session_init_and_an_unanswered_gate_ends_with_the_launch() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("index.sqlite3");
        let store = Store::open(&path)?;
        let run = store.start_recording(Client::Claude, None, None, None, None, false)?;
        let mut tap = Tap::open(&path, run, Protocol::Claude)?;
        let request = json!({
            "type":"control_request","request_id":"req-1",
            "request":{"subtype":"can_use_tool","input":{"command":"PRIVATE_CLAUDE_CANARY"}}
        });
        observe(&mut tap, request.clone(), true);
        assert!(store.recording_approvals(run)?.is_empty());
        observe(
            &mut tap,
            json!({"type":"system","subtype":"init","session_id":SESSION}),
            true,
        );
        observe(&mut tap, request.clone(), true);
        observe(
            &mut tap,
            json!({
                "type":"control_response","response":{
                    "request_id":"req-1","subtype":"success","response":{"behavior":"deny"}
                }
            }),
            false,
        );
        observe(
            &mut tap,
            json!({"type":"system","subtype":"init","session_id":OTHER}),
            true,
        );
        observe(&mut tap, request.clone(), true);
        let exit_at = now();
        store.finish_recording(run, 42, 0, exit_at)?;
        observe(&mut tap, request, true);
        let first = store.session_approvals(Client::Claude, SESSION)?;
        let second = store.session_approvals(Client::Claude, OTHER)?;
        assert_eq!(first.len(), 1);
        assert_eq!(second.len(), 1);
        assert!(!first[0].native_start);
        assert_eq!(first[0].resolution, Some(Resolution::Denied));
        assert_eq!(second[0].resolution, Some(Resolution::Ended));
        assert_eq!(second[0].end, Some(exit_at));
        assert!(!second[0].resolution.unwrap().host_replied());
        assert_eq!(store.recording(run)?.pending_approvals, 0);
        Ok(())
    }

    #[test]
    fn relay_forwards_large_and_non_json_frames_byte_for_byte() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("index.sqlite3");
        let store = Store::open(&path)?;
        let run = store.start_recording(Client::Claude, None, None, None, None, false)?;
        let observer = Observer::open(&path, run, Protocol::Claude)?;
        let mut decoder = Decoder::new(Protocol::Claude);
        let mut bytes = vec![b'x'; MAX_FRAME + 1];
        bytes.extend_from_slice(b"\r\n\xff\n{\"type\":\"system\",\"subtype\":\"init\",\"session_id\":\"01a21205-98dd-7ec3-a602-799549906d41\"}\n");
        bytes.extend_from_slice(json!({
            "type": "control_request",
            "request_id": "req",
            "request": { "subtype": "can_use_tool", "input": { "content": "x".repeat(300_000) } }
        }).to_string().as_bytes());
        bytes.push(b'\n');
        let mut output = Vec::new();
        let mut skipped = 0;
        forward(
            &mut Cursor::new(&bytes),
            &mut output,
            true,
            |frame, received| {
                if let Some(frame) = frame {
                    decoder.decode(frame, true, received, |event| observer.save(event).unwrap());
                } else {
                    skipped += 1;
                }
            },
        )?;
        assert_eq!(output, bytes);
        assert_eq!(skipped, 1);
        assert_eq!(store.recording_approvals(run)?.len(), 1);
        Ok(())
    }
}
