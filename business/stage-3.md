# Stage 3 · Request evidence

[VPM-56](https://linear.app/posaas-labs/issue/VPM-56/stage-3-decide-whether-an-always-on-decomposing-proxy-is-worth-running)
asks whether continuous request capture pays for itself for Claude Code and
Codex on their normal subscriptions.

## Decision

Keep the native provider connections. Use the client journals for routine
context analysis and add request evidence to the existing Context view.
Use an approved, short native diagnostic when a repeatable gap changes a
decision about the harness, tools or prompts.

## Evidence from existing sessions

The local sample contained 47 sessions over seven days with at least one
positive input change within a model and compaction segment. It included 17
Claude Code and 30 Codex sessions. The six largest changes in distinct
sessions per client and the separately accepted Hop example were inspected.
This selection was for finding gaps. It cannot estimate how often they occur.

| Case | Reported input change | Evidence and remaining gap |
| --- | ---: | --- |
| Claude Code, Hop #6 | +7,320 | Two messages added under the same saved system and tool definitions. Visible results estimate ~4,258, including ~4,047 for a README read in Actions. Visible calls estimate ~129. Two blocks are opaque and the estimated remainder is ~2,933. |
| Claude Code, Hop #7 | +677 | One changed message body is unavailable. Lens keeps the measured change and labels the partial evidence. |
| Claude Code, mixed request source | +14,292 | The saved requests belong to different request sources. Lens preserves the reported counts and identifies the boundary. |
| Codex #324 | +12,785 | A typed workspace instruction entry in the journal estimates ~5,142. Linked tool text estimates ~85. The typed entry is an investigative lead. Its exact membership in this request is unavailable. |
| Codex #31 | +17,878 | Linked tool text estimates ~53. Typed entries in the interval are unavailable, leaving the cause open. |

Claude Code can emit per-request context records in the local transcript.
Lens uses exact assistant request references and saved, ordered message lists.
It checks changed bodies against the recorded content hashes. A missing or
unverifiable body falls outside the visible estimate. When the recorded request
source changes, the evidence shows the boundary. For Codex, the existing
usage samples remain the basis of the timeline. The typed journal entries
identify sources within the interval. Their membership in the provider input
remains unavailable. Either client can omit material from its capture.

Claude can sum the input of several message iterations in one response.
When their individual counters reconcile exactly with the reported total,
the request evidence shows each input and preserves the provider total.
Such pairs are excluded from comparable growth examples.

## Native Codex subscription check

Two short runs of a synthetic file read used the same installed Codex 0.172.0
and native subscription sign-in. Control wall time was 13.37 seconds and
trace-enabled wall time was 10.99 seconds. These are launch durations for
two smoke runs. A latency or CPU estimate requires repeated measurements.
Each run produced one accepted native OTLP log batch, seven retained events
and zero rejected batches in Lens. In each session the journal's two native
usage records agreed with its reported counters for the exercise.

The native reducer from the same binary matched the trace to the second
session and found two completed calls with both prepared-prompt and wire
payload references. The raw trace was temporary and was removed after
verification. Lens's timing database retains filtered local events. Raw
prompts and traces stay under the client or the operator's control.

The [Codex rollout trace instructions](https://github.com/openai/codex/blob/rust-v0.172.0/codex-rs/rollout-trace/README.md)
describe the opt-in capture and same-binary reduction. [Claude Code's change log](https://code.claude.com/docs/en/changelog#21300)
and [usage monitoring documentation](https://code.claude.com/docs/en/monitoring-usage#api-request-body-event)
describe its transcript and diagnostic capabilities. Additional live Claude
Code diagnostics were outside the approved runs.

## Proxy adoption

The published [claude-tap support matrix](https://github.com/liaohch3/claude-tap/blob/main/docs/support-matrix.md)
shows a Codex subscription smoke test using HTTP with WebSockets disabled.
Its WebSocket test is a unit test. [The evaluated tokview implementation](https://github.com/chopratejas/tokview/blob/e28578d046e15db7492ab6387564248fde4524d8/src/tokview/server.py#L301)
forwards that traffic as HTTP SSE and buffers WebSocket responses. Claude
Code's [authentication and credential-use rules](https://code.claude.com/docs/en/legal-and-compliance#authentication-and-credential-use)
also constrain how native authentication can be used.

The always-on proxy's OAuth and plan accounting, native streaming behavior,
latency, CPU, client-update reliability, and raw-capture retention were left
unmeasured. Those are adoption gates. Reopen the decision when an identified
gap survives the native diagnostic and prevents a concrete workflow change.
