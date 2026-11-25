use std::collections::HashSet;
use std::io::{self, Read, Write};
use std::path::Path;
use std::process::Child;
use std::sync::{Arc, Mutex, mpsc};
use std::thread;

use anyhow::{Context, Result};
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::store::Store;
use super::{native_id, now};

// The relay still forwards frames exceeding this inspection budget unchanged.
const MAX_FRAME: usize = 256 * 1024;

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
    claude_session: Option<String>,
    sessions: HashSet<String>,
    failure_reported: bool,
}

impl Observer {
    pub(super) fn open(db: &Path, run: i64, protocol: Protocol) -> Result<Self> {
        let store = Store::open(db)?;
        store.enable_approval_stream(run)?;
        Ok(Self {
            store,
            run,
            protocol,
            claude_session: None,
            sessions: HashSet::new(),
            failure_reported: false,
        })
    }

    fn observe(&mut self, frame: &[u8], from_client: bool) {
        let Ok(frame) = serde_json::from_slice::<Value>(frame) else {
            return;
        };
        let result = if from_client {
            self.observe_client(&frame)
        } else {
            self.observe_host(&frame)
        };
        if result.is_err() && !self.failure_reported {
            self.failure_reported = true;
            let _ = self.store.reject_batch(self.run);
            let _ = writeln!(
                io::stderr().lock(),
                "Lens could not save an approval event."
            );
        }
    }

    fn observe_client(&mut self, frame: &Value) -> Result<()> {
        match self.protocol {
            Protocol::Codex => {
                let params = &frame["params"];
                let session = params["threadId"].as_str().and_then(native_id);
                match frame["method"].as_str() {
                    Some("thread/started") => {
                        self.link_session(params["thread"]["id"].as_str().and_then(native_id))?;
                    }
                    Some("turn/started") => self.link_session(session)?,
                    Some(
                        "item/commandExecution/requestApproval"
                        | "item/fileChange/requestApproval"
                        | "item/permissions/requestApproval",
                    ) => {
                        self.start(&frame["id"], session, params["startedAtMs"].as_i64())?;
                    }
                    Some("serverRequest/resolved") => {
                        self.resolve(&params["requestId"], Resolution::Resolved)?;
                    }
                    _ => {}
                }
            }
            Protocol::Claude => {
                if let Some(session) = frame["session_id"].as_str().and_then(native_id) {
                    if self.claude_session.as_deref() != Some(session.as_str()) {
                        self.link_session(Some(session.clone()))?;
                    }
                    self.claude_session = Some(session);
                }
                match frame["type"].as_str() {
                    Some("control_request")
                        if frame["request"]["subtype"].as_str() == Some("can_use_tool") =>
                    {
                        self.start(&frame["request_id"], self.claude_session.clone(), None)?;
                    }
                    Some("control_cancel_request") => {
                        self.resolve(&frame["request_id"], Resolution::Resolved)?;
                    }
                    _ => {}
                }
            }
        }
        Ok(())
    }

    fn link_session(&mut self, session: Option<String>) -> Result<()> {
        if let Some(session) = session.filter(|session| !self.sessions.contains(session)) {
            self.store.link_stream_session(self.run, &session)?;
            self.sessions.insert(session);
        }
        Ok(())
    }

    fn observe_host(&self, frame: &Value) -> Result<()> {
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
                self.resolve(&frame["id"], resolution)?;
            }
            Protocol::Claude if frame["type"].as_str() == Some("control_response") => {
                let response = &frame["response"];
                let resolution = match response["response"]["behavior"].as_str() {
                    Some("allow") => Resolution::Allowed,
                    Some("deny") => Resolution::Denied,
                    _ => Resolution::Replied,
                };
                self.resolve(&response["request_id"], resolution)?;
            }
            _ => {}
        }
        Ok(())
    }

    fn start(&self, id: &Value, session: Option<String>, native_start: Option<i64>) -> Result<()> {
        if let (Some(id), Some(session)) = (request_key(id), session) {
            let seen = now();
            let native = native_start.filter(|start| *start > 0 && *start <= seen);
            self.store.start_approval(
                self.run,
                &id,
                &session,
                native.unwrap_or(seen),
                native.is_some(),
            )?;
        }
        Ok(())
    }

    fn resolve(&self, id: &Value, resolution: Resolution) -> Result<()> {
        if let Some(id) = request_key(id) {
            self.store.resolve_approval(self.run, &id, resolution)?;
        }
        Ok(())
    }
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

pub(super) fn relay(
    child: &mut Child,
    observer: Observer,
) -> Result<mpsc::Receiver<io::Result<()>>> {
    let mut input = child.stdin.take().context("open client input pipe")?;
    let mut output = child.stdout.take().context("open client output pipe")?;
    let observer = Arc::new(Mutex::new(observer));
    let from_host = Arc::clone(&observer);
    thread::Builder::new()
        .name("lens-approval-input".into())
        .spawn(move || {
            let _ = forward(&mut io::stdin().lock(), &mut input, &from_host, false);
        })?;
    let (done, received) = mpsc::channel();
    thread::Builder::new()
        .name("lens-approval-output".into())
        .spawn(move || {
            let result = forward(&mut output, &mut io::stdout().lock(), &observer, true);
            let _ = done.send(result);
        })?;
    Ok(received)
}

fn forward(
    reader: &mut impl Read,
    writer: &mut impl Write,
    observer: &Mutex<Observer>,
    from_client: bool,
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
        for part in chunk[..size].split_inclusive(|b| *b == b'\n') {
            if let Some(line) = frame.as_mut() {
                if line.len() + part.len() <= MAX_FRAME {
                    line.extend_from_slice(part);
                } else {
                    frame = None;
                }
            }
            if part.ends_with(b"\n") {
                if let Some(line) = frame.as_mut() {
                    // Observe before forwarding this line so a fast host reply
                    // cannot arrive before the request has been recorded.
                    if let Ok(mut observer) = observer.lock() {
                        observer.observe(line, from_client);
                    }
                    line.clear();
                } else {
                    frame = Some(Vec::new());
                }
            }
        }
        writer.write_all(&chunk[..size])?;
        writer.flush()?;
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

    fn observe(observer: &mut Observer, frame: Value, from_client: bool) {
        observer.observe(frame.to_string().as_bytes(), from_client);
    }

    #[test]
    fn codex_uses_native_start_and_keeps_the_host_reply() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("index.sqlite3");
        let store = Store::open(&path)?;
        let run = store.start_recording(Client::Codex, None, None, None, None, true)?;
        let mut tap = Observer::open(&path, run, Protocol::Codex)?;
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
        observe(
            &mut tap,
            json!({"id":7,"result":{"decision":"accept"}}),
            false,
        );
        observe(
            &mut tap,
            json!({
                "method":"serverRequest/resolved","params":{"requestId":7,"threadId":SESSION}
            }),
            true,
        );
        let timings = store.session_approvals(Client::Codex, SESSION)?;
        assert_eq!(store.recording(run)?.pending_approvals, 0);
        assert_eq!(timings.len(), 1);
        assert_eq!(timings[0].start, start);
        assert!(timings[0].native_start);
        assert_eq!(timings[0].resolution, Some(Resolution::Allowed));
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
        let mut tap = Observer::open(&path, run, Protocol::Claude)?;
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
        store.finish_recording(run, 42, 0)?;
        observe(&mut tap, request, true);
        let first = store.session_approvals(Client::Claude, SESSION)?;
        let second = store.session_approvals(Client::Claude, OTHER)?;
        assert_eq!(first.len(), 1);
        assert_eq!(second.len(), 1);
        assert!(!first[0].native_start);
        assert_eq!(first[0].resolution, Some(Resolution::Denied));
        assert_eq!(second[0].resolution, Some(Resolution::Ended));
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
        let tap = Mutex::new(Observer::open(&path, run, Protocol::Claude)?);
        let mut bytes = vec![b'x'; MAX_FRAME + 1];
        bytes.extend_from_slice(b"\r\n\xff\n{\"type\":\"system\",\"subtype\":\"init\",\"session_id\":\"01a21205-98dd-7ec3-a602-799549906d41\"}\n");
        bytes.extend_from_slice(b"{\"type\":\"control_request\",\"request_id\":\"req\",\"request\":{\"subtype\":\"can_use_tool\"}}\n");
        let mut output = Vec::new();
        forward(&mut Cursor::new(&bytes), &mut output, &tap, true)?;
        assert_eq!(output, bytes);
        assert_eq!(store.recording_approvals(run)?.len(), 1);
        Ok(())
    }
}
