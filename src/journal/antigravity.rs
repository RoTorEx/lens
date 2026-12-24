use chrono::DateTime;
use serde::Deserialize;
use serde_json::Value;

use super::{IndexEvent, Usage};

pub(crate) const CONTEXT_RECORDS: &[&[u8]] = &[
    b"\"USER_INPUT\"",
    b"\"SYSTEM_MESSAGE\"",
    b"\"PLANNER_RESPONSE\"",
    b"\"CHECKPOINT\"",
];

pub(crate) fn user_text(record: &Value) -> Option<&str> {
    if record["type"] != "USER_INPUT" || record["source"] != "USER_EXPLICIT" {
        return None;
    }
    let text = record["content"].as_str()?.trim();
    match text.strip_prefix("<USER_REQUEST>") {
        Some(body) => Some(body.split_once("</USER_REQUEST>")?.0.trim()),
        None => Some(text),
    }
}

#[derive(Deserialize)]
struct Step<'a> {
    #[serde(rename = "type")]
    kind: &'a str,
    status: Option<&'a str>,
    step_index: Option<u64>,
    created_at: Option<&'a str>,
    model: Option<&'a str>,
    input_tokens: Option<i64>,
    cache_read_tokens: Option<i64>,
    output_tokens: Option<i64>,
}

impl Step<'_> {
    fn sample(&self) -> Option<(String, Usage)> {
        let input = self.input_tokens.filter(|n| *n >= 0)?;
        let cached = self.cache_read_tokens.filter(|n| *n >= 0)?;
        let output = self.output_tokens.filter(|n| *n >= 0)?;
        // The native input excludes cache reads. Output includes thinking.
        Some((
            format!("step:{}", self.step_index?),
            Usage {
                input: input.checked_add(cached)?,
                cached: Some(cached),
                output,
            },
        ))
    }
}

pub(super) fn indexing(line: &[u8]) -> serde_json::Result<(Option<i64>, IndexEvent<'_>)> {
    let step = serde_json::from_slice::<Step<'_>>(line)?;
    let at = step
        .created_at
        .and_then(|value| DateTime::parse_from_rfc3339(value).ok())
        .map(|date| date.timestamp_millis());
    let mut event = IndexEvent::default();
    match (step.kind, step.status) {
        ("PLANNER_RESPONSE", Some("DONE")) => {
            event.request = step.sample();
            event.model = step.model;
        }
        // A checkpoint has its own counters but is not a planner request.
        ("CHECKPOINT", Some("DONE")) => event.compaction = Some("CHECKPOINT"),
        _ => {}
    }
    Ok((at, event))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{index::Index, journal::Discovery};
    use serde_json::json;
    use std::fs;

    #[test]
    fn normalizes_the_native_planner_meter_once() {
        let original = json!({"type":"PLANNER_RESPONSE", "status":"DONE", "step_index":7,
            "created_at":"2026-12-02T10:00:00Z", "model":"fixture-model",
            "input_tokens":14,"cache_read_tokens":9,"output_tokens":7});
        let bytes = serde_json::to_vec(&original).unwrap();
        let (at, first) = indexing(&bytes).unwrap();
        assert_eq!(at, Some(1_796_205_600_000));
        assert_eq!(
            first.request,
            Some((
                "step:7".into(),
                Usage {
                    input: 23,
                    cached: Some(9),
                    output: 7
                }
            ))
        );
        for (field, value) in [
            ("type", json!("CHECKPOINT")),
            ("status", json!("RUNNING")),
            ("step_index", json!(null)),
            ("input_tokens", json!(null)),
            ("cache_read_tokens", json!(-1)),
            ("cache_read_tokens", json!(null)),
            ("input_tokens", json!(i64::MAX)),
        ] {
            let mut changed = original.clone();
            changed[field] = value;
            assert!(
                indexing(&serde_json::to_vec(&changed).unwrap())
                    .unwrap()
                    .1
                    .request
                    .is_none()
            );
        }
    }

    #[test]
    fn only_a_completed_checkpoint_marks_a_compaction() {
        for (kind, status, marker) in [
            ("CHECKPOINT", json!("DONE"), Some("CHECKPOINT")),
            ("CHECKPOINT", json!("RUNNING"), None),
            ("CHECKPOINT", json!(null), None),
            ("PLANNER_RESPONSE", json!("DONE"), None),
        ] {
            let step = json!({"type":kind,"source":"SYSTEM","status":status,"step_index":7,
                "created_at":"2026-12-02T10:00:00Z","content":"Short summary",
                "input_tokens":14,"cache_read_tokens":9,"output_tokens":7});
            let bytes = serde_json::to_vec(&step).unwrap();
            let (at, event) = indexing(&bytes).unwrap();
            assert_eq!(at, Some(1_796_205_600_000));
            assert_eq!(event.compaction, marker);
            assert_eq!(event.request.is_some(), kind == "PLANNER_RESPONSE");
        }
    }

    #[test]
    fn unreadable_transcript_keeps_the_last_indexed_step() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let path = root.join(".gemini/antigravity-cli/brain/12345678-9012-3456-7890-123456789012/.system_generated/logs/transcript_full.jsonl");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let step = json!({"type":"PLANNER_RESPONSE","status":"DONE","step_index":1,
            "input_tokens":14,"cache_read_tokens":9,"output_tokens":7});
        fs::write(&path, format!("{step}\n")).unwrap();
        let discover = || Discovery::read(root, &root.join(".claude"), &root.join(".codex"));
        let mut index = Index::open(&root.join("lens.db")).unwrap();
        assert_eq!(index.refresh(&discover()).unwrap().unreadable, 0);
        fs::write(&path, format!("{step}\n{step}\n")).unwrap();
        let changed = discover();
        fs::remove_file(path).unwrap();
        assert_eq!(index.refresh(&changed).unwrap().unreadable, 1);
        let (_, requests, _) = index
            .timeline("antigravity:12345678-9012-3456-7890-123456789012")
            .unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].usage.input, 23);
    }
}
