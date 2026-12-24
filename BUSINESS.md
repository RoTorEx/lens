# Business

## Purpose

Lens helps the operator of Codex, Claude Code, Qwen Code, Kimi Code, Antigravity CLI and Gemini CLI see which sessions put the most
pressure on the context window and identify concrete sources of large tool output.
Its first milestone implements [VPM-52](https://linear.app/posaas-labs/issue/VPM-52/stage-0-list-sessions-and-per-request-token-growth-from-claude-code).

## Workflows

1. Find local sessions by recent activity, name, project or peak input in the
   local dashboard, then explain one session's growth and composition.
2. Open a tool result or a weekly example at its receiving request and refresh that session in place.
3. Compare a later session after changing the workflow.
4. Record a normal subscription session and inspect its timing, permission
   activity, slow tools and observed failures.
5. Collect dated evidence for an on-request harness review. Decide which
   changes to try and remeasure accepted fixes.

A session ID identifies a whole client journal. A numbered request is a distinct
usage sample in that journal. The session detail shows the latest logged model,
and the timeline marks switches between request models. Tool estimates refer
to visible result text. The estimated size of a result can differ from how much
of it entered a request. Tool activity connects the issuing request to the later
request associated with its result. The timeline lists issued calls separately
from the size of incoming tool results.

## Invariants

- The index is derived from read-only local journals. It stores metadata,
  counters and source positions. It contains neither prompts nor tool output.
- Claude and Codex profiles may link their journal roots directly to the
  corresponding absolute default directory under the user's home. Discovery
  reads the native path in that case and skips unrelated or nested links.
- A repeated token sample does not create another request. A Claude Code sample
  includes uncached input plus cache reads and cache creation. A Codex sample
  uses the recorded total input and cache-read subset.
- An incomplete last record is eligible when a later refresh sees its newline.
  A replaced, rewritten or truncated journal is reindexed transactionally.
- Antigravity reads only the full transcript under
  `~/.gemini/antigravity-cli/brain/<conversation-id>/.system_generated/logs/`.
  One completed planner step with complete counters yields one request.
  Gross input adds uncached input and cache reads. Output includes thinking.
  Repeated observations of one step revise its counters at its first position.
  Generic activity and checkpoint records do not supply planner usage.
  A completed checkpoint is a compaction. Its text is the summary that
  replaces the earlier context, including user requests that were still
  waiting. Its own tokens are not in any total.
- When Lens starts to read more from one client's journals, it raises that
  client's reader revision (`Client::reader`). The next refresh reindexes only
  those journals, once. Saved baselines and other clients stay as they are.
- Gemini CLI main chats use the full session ID from their header. A JSONL
  continuation supersedes the older JSON copy. Replacements, removals and
  rewinds govern which assistant messages survive. Each surviving message
  with native input and output counters contributes once. Input already
  contains cache reads. Output sums candidates and thoughts. The reported
  total may also include tool-use prompt tokens and is never added again.
- The JSON review's per-client file inventory counts distinct recognized
  sessions at refresh time, including chat commands with no metered reply.
  Dated usage counts only the requests in the selected period.
- Local tool text estimates and provider-reported input change are separate
  measurements. The journal can expose only part of a tool result.
- Unattributed growth is the signed difference between a reported input rise
  and linked visible tool text estimates within the same model and compaction
  segment. It includes sources that the journal cannot attribute.
- A Codex script can refer to multiple named tools. Lens labels those references
  and estimates the wrapper result once.
- The interactive list sorts by the latest recorded model request. Its age
  approximates the time since that request, and its creation date comes from
  the first recorded activity. Lens stores timestamps in UTC and presents
  them in the machine's local time. Project details display one path using
  the local Git root when available. The text list ranks sessions by peak input.
- Display names use client titles or compact first-message previews. Lens
  holds them in memory and preserves client records as read-only sources.
  Claude Code child journals and sidechain events are skipped.

## Dashboard

- `/` shows every session and one session as iterations. A pause is a gap
  above 15 minutes between iterations and always takes the same width. The
  input of each request is split into instructions, results by destination,
  messages and the unexplained rest; the parts add up to the reported input.
  An outcome comes from the log's own turn end; "ended with a question" only
  means that the last reply ends with a question mark. Codex commands keep
  their own time and exit code, and the page says that the log does not name
  the script that ran them.
- The input and output of a call are read from its log records when it is
  opened. They are never stored, cached or logged, and travel only to the
  loopback page. Values that look like keys are replaced before the text
  leaves the reader, and there is no way to show them; the page says that the
  check can miss one. Prompts, answers and call labels pass the same check.
- Home and the session view include Claude Code subagents: their tokens,
  requests, calls and failures. The first page that shows a total already has
  them, so a total without them never appears there. Their logs are read next
  to the session's own log; a request copied from another log counts once.
  Overview, Sessions, the terminal viewer and `lens mcp` count the main agent
  only, and those pages are labelled. "Worked" time is the main agent's.
- "What did the tokens go on?" splits the burned total, not the size of
  results: a result counts again in every request that read it. What a
  subagent burned goes to Subagents, whatever it read itself. A log that could
  not be read to the end counts as not explained. With one destination chosen,
  every number of tokens on the page means only that destination and carries
  `~`; the usual line is hidden because it is not known for a part.
- The API price is the total that Claude Code records, never a price that Lens
  works out. The client keeps counting after `/clear`, and a record can miss
  an earlier run, so the price is shown only when its input is between 98% and
  125% of the session's own input. It belongs to the whole session and is not
  cut to a period.
- Home counts requests inside whole local days: a period of 7 days is today
  and the 6 days before it. A session that also ran earlier shows its whole
  total in a separate column. "Usual" is a straight line through the sessions
  of the period on logarithmic axes; "well above" is 1.5 times that. All
  charts and the table add up the same 15-minute slots. A call belongs to
  the slot of the request that sent it. Calls stay unknown until every log of
  the period has been read, so a partial sum is never shown. "–" means that
  the log does not hold the figure; it is not zero.
- The dashboard is served by the binary on loopback for the operator's own
  browser. It reads the index and journals on request. It stores only
  numbers: per session and 15-minute slot, the iterations, calls, failures
  and input by destination, tied to the exact journal revision. Display names and prompt previews travel only to that page and to
  the agent that runs `lens mcp`. The served page loads scripts from the
  dashboard origin and cannot be framed by another page.
- The list uses index data only: counters, peak, cache share, compactions,
  activity span and a downsampled input series. Tool attribution is read per
  session when it is opened, because a journal scan per listed session is too
  slow for hundreds of sessions. Peak and sparklines describe the whole
  journal. Period totals count requests by timestamp and weight cache share
  only by input with a cache counter. A Codex approval reviewer is identified
  by the recorded `codex-auto-review` model. The list hides these reviews by
  default and shows their count. Unknown provenance stays visible. The
  breadcrumb restores the filtered and sorted list and its focused session.
- An iteration is one turn of the agent: a user prompt that starts it and
  every request until the next such prompt. Requests before the first
  recorded prompt form their own group. A message the user sends while the
  agent is working is a follow-up inside the running iteration: Claude
  records it as a `queued_command` attachment, Codex as a user message after
  the agent started working in the current `task_started` turn. A follow-up
  is associated with the next observed usage sample in journal order. A
  later entry without a sample stays pending. A snapshot can establish
  membership independently. The tree lists iterations and requests newest
  first; calls keep their execution order.
- A request lists the calls it issued in journal order, each with separate
  argument and result estimates and the linked request, when observed.
  Qwen background task notifications are estimated as results. Their native
  tool call IDs can link to the originating requests. Notifications
  without a known source stay visible. The comparison also shows observed
  changes in the number of unsized attachments separately from token totals.
  A Claude snapshot can confirm a result by its tool call identity. The
  comparison of two snapshots uses recorded message identities and keeps
  separate counts of additions, removals, and missing bodies. Journal-order
  comparisons use estimated category changes. Model, compaction and known
  request-source changes end the comparison.
- Overview reads the index only, like the list, for the sessions active in
  the period, with automated reviews hidden unless included. Lifetime
  figures describe each whole session: requests, first recorded input (the
  cold start), peak, summed input and output, observed compactions, and
  the first compaction that has requests on both sides. Period totals count
  requests timestamped inside the period. Activity is bucketed by hour on
  the server and by local day or week in the browser. Medians and means
  are taken across sessions.
- Active time sums the pauses between consecutive dated requests and
  leaves out any pause longer than the idle gap. A session is active now
  when its last request is within the idle gap. Active time covers model,
  tool and operator time together.
- The typical-input curve gives the quartiles of reported input at sampled
  request numbers across sessions that reached them, and stops where too
  few sessions remain. A compaction lowers later inputs, so the curve
  describes recorded input, not context without compaction.
- The recommended session length is the lower quartile of the requests,
  and separately of the active time, before the first compaction, across
  sessions with such a compaction. Three in four of them compacted later.
  Below the minimum number of sessions, no recommendation is shown. It
  is a guide from the operator's history, not a provider limit.
- A Harness label belongs to a session only through a recorded launch
  linked to its exact native ID. Overview marks the first recorded launch
  of each label and compares recorded sessions by label. Other sessions
  stay ungrouped rather than being dated into a version.
- The session Summary uses the session API only. Iterations, compactions
  (input of the last request before and the first after), tool calls,
  repeated targets and request pauses are derived in the browser, and
  `lens_session_summary` derives the same figures with the same rules. A
  repeat is a second call of one tool on the same named file or target.
  Shell calls are labelled by program only and are grouped by program
  instead. A skill call shows the skill name and never its arguments.
- A request key is scoped to its session and stable when new samples append.
  The journal revision identifies the selected data. Request lookups with
  a revision can return a retained matching view or an explicit stale
  response. The browser restores the selected key on refresh, explains a
  missing key before falling back, and keeps the last successful view after
  a temporary load failure.
- Claude journals record each request's message list as a chain of
  `api-request` deltas (`base`, `keep`, `tail` hashes), its system blocks and
  tools as `api-request-shape`, and some bodies as `api-request-blob`. Lens
  replays the chain from the usage sample's `requestRef` and matches the
  remaining bodies against transcript lines by the SHA-256 of their compact,
  key-sorted JSON, merging assistant fragments and parallel tool results.
  Injected system text, command output and notifications count as system
  reminders, not prompts.
  The request's startup is its shape: system prompt, built-in tools and MCP
  tools. A referenced body the journal does not hold is counted as missing.
- Other journals use journal order: a message reaches the next request whose
  usage is recorded after it; Codex model output reaches the request after
  the one that produced it unless a compaction removed it first. Items
  recorded before the first request's prompt are replayed history of that
  request; the opening prompt is part of Codex's startup estimate. A
  compaction starts a new segment. Codex replays the latest replacement
  history before a sample, keeping the observed user messages and summary.
  Within a segment a repeated explicit item ID is counted once.
- Text is tokenized in memory with o200k and dropped. For Claude, assistant
  text, call arguments, visible thinking and tool results are scaled by the
  session's ratio of reported output (minus thinking) to the o200k estimate
  of the same visible output; input deltas of tool-heavy requests support the
  same scale. Prompts, system text, summaries and definitions stay raw. Images count one token per
  28×28 px patch with the long edge capped at 2576 px; deltas of requests that
  added one screenshot confirmed this scale. Hidden Claude thinking uses the
  response's `thinking_tokens`, Codex reasoning its `reasoning_output_tokens`.
- The signed remainder is reported input minus the estimated known
  categories. A missing startup size stays unknown. The initial Codex
  estimate is used within the original model and segment. The stacked
  chart mode is offered when most requests have recorded snapshot membership.
- The window is Codex's observed `model_context_window` for the request's
  model, or a same-model Claude baseline reference. A compaction resets
  the chart. Observed compaction counts include boundaries awaiting a
  subsequent request. A comparison requires requests on both sides.
- A session is Recorded when a Lens recording observed its exact client and
  native ID through the launch, OTLP, or approval stream. Recording
  availability can change independently of the journal revision. The timing
  endpoint uses the same linkage as Time and reports source coverage. The
  journal span and launch wall time remain separate. Timing draws observed
  events by source and links journal request numbers into Context only
  when both views share a revision.

## Decisions

| Value | Meaning | Source |
| --- | --- | --- |
| Seven days | Default rolling report window, based on last recorded activity | Stage 0 use case |
| Thirty days | Minimum real-journal history for initial verification | VPM-52 |
| Under one minute | Target for a complete first import on the operator's Mac | VPM-52 |
| Five sessions | Sample for exact request counter verification across both clients | VPM-52 |
| Six characters | Typical short session ID length in the TUI, extended when needed for unambiguous lookup | Keep more room for the session name |
| Two weeks | Check whether the reports have caused a concrete workflow change before investing further | VPM-52 |
| One `hi` | Minimal first-request probe for a control baseline | VPM-53 |
| Fifteen minutes | Idle gap: a longer pause between requests is excluded from active time, and a session is active now within it (`IDLE_GAP_MS`, `IDLE_GAP`) | Typical pause before stepping away; protected by `active_time_skips_idle_pauses_and_undated_requests` |
| Ten sessions | Minimum sessions at a request number for the typical-input curve (`CURVE_MIN_SESSIONS`); fewer make quartiles noise | Real 7-day curve was erratic beyond request 150 with three; `curve_stops_below_the_minimum_session_count` |
| Five sessions, lower quartile | Minimum sessions with a first compaction and the quantile used for the recommended length (`RECOMMEND_MIN`, `RECOMMEND_Q`) | Three in four compactions happen later; fewer sessions give no recommendation |
| 64 KiB | Largest `lens mcp` tool result (`MAX_RESULT_BYTES`). A larger result is a tool error asking for a narrower call | Keeps one call a small share of an agent's context. Fifty listed sessions measured about 29 KB on the operator's history. Protected by the payload assertion in `read_tools_return_bounded_views_of_indexed_sessions` |
| 480 characters | Longest assistant reply preview kept for message search (`ASSISTANT_PREVIEW_CHARS`); prompts keep their 160-character display preview | Long enough to recognise a decision or answer, short enough that 30 matches stay a few kilobytes |

## Stage boundary

Lens prioritizes sessions on the operator's existing coding-agent subscriptions.
Verify each client in its regular subscription mode using the plan's usual
sign-in or credentials. Separately billed provider API integrations are deferred.

Stage 0 is local journal analysis for Claude Code and Codex. Stage 1 measures
the first request and compares saved startup baselines across harness versions.
Stage 1a uses the recorded requests to browse context snapshots and their
associated actions inside each session.
Stage 2 adds opt-in native telemetry and a timing view for the operator's
subscription sessions ([VPM-54](https://linear.app/posaas-labs/issue/VPM-54/stage-2a-collect-native-opentelemetry-from-coding-agents-into-vibe)).
The [Stage 3 decision](business/stage-3.md) uses native journal evidence and
opt-in diagnostics for Claude Code and Codex. The normal subscription
workflow uses the native provider connection. A continuous request proxy
requires a reproducible gap that changes an operator decision and equivalent
authentication, streaming, usage accounting, and privacy.
Stage 4 adds a [weekly review workflow](business/stage-4.md). Lens collects
observations by date. The shared supervisor skill turns them into a short
scorecard, proposals and follow-up checks for the operator.
Stage 5 connects these workflows inside the terminal. Sessions leads to
Context, Baselines, Time, recordings and weekly examples. The text commands
and versioned review JSON remain available for repeatable inspection.

The [roadmap](ROADMAP.md) tracks the stage outcomes and acceptance checks.

## Session timing

- `lens -- codex`, `lens -- claude`, `lens -- qwen` and `lens -- kimi` start recorded launches. The first
  `--` ends Lens option parsing. Other native programs launch without a
  recording. `lens watch` serves the local dashboard for existing journals;
  `lens` with no command opens the terminal viewer, which also covers
  timing recordings. Its only command option is the local port; the period,
  client and session are chosen in the browser.
- An opt-in launch uses the installed client's authentication, permissions and
  terminal. The ephemeral Lens receiver listens on loopback and persists
  metadata in a private local SQLite file. Receiver filtering discards prompt
  and tool text, raw arguments, account identity and raw errors.
- The same request categories and tool links apply across the four clients.
  Qwen and Kimi use recorded prompt, output and tool records in journal order.
  Their launch time and exit status are recorded locally, and an explicit native
  session ID links the launch. Missing startup, telemetry or request membership
  evidence remains visible as unavailable. Kimi turn usage includes cached
  reads, cache creation and uncached input. Duplicate step and session totals
  are excluded. Qwen output includes reasoning in the provider's candidate count.
- If local recording setup fails, Lens prints the reason and starts the same
  selected native executable with the original arguments and environment.
  Explicit Codex OTLP overrides use this path and retain the operator's
  exporter settings.
- A launch may include more than one native session. An exact native ID links
  events to a journal. Resumed sessions keep the provenance of each launch.
  The index can be refreshed independently of telemetry capture.
- Sources and gaps are visible. A missing signal leaves the relevant measure
  unavailable. A journal call-to-result interval can include waiting as well
  as tool execution. Only verified permission wait spans contribute to
  measured waiting, and parallel wait spans are merged before totaling.
- Native stdio approval requests and replies form an independent timing
  source. They link by exact session and request identity. A native request
  timestamp takes precedence over stream arrival time. A live request stays
  pending until the host replies or the client resolves it. A host can reply
  automatically, so these durations describe the host rather than exclusively
  the user. Stream payloads stay in the native communication channel.
- Each launch carries client, installed harness and project kernel versions
  when available. Managed exporter restrictions remain in effect. Harness
  enforcement and shared hook changes are owned by VPM-55.
- The session timeline joins the journal and retained hook events by client
  and exact session identity, using the producer's session hash. It orders
  those observations by timestamp. A hook is a session event with its own
  timestamp and outcome. Rules match and drift, guide reads, Git guard
  decisions, and compaction reminders come from the local hook log.
- A standalone check command can carry a recognized name and the outcome
  the client observed. A compound shell command has one outcome for the full
  script. A current recording heartbeat represents an open client. The
  latest recorded model request represents separate journal activity.

## Context history

- Each recorded usage sample has a numeric snapshot. A user prompt is a
  collapsible group of the requests recorded before the next prompt. For
  Claude Code grouping, Lens filters tool results, meta messages and
  compaction summaries. Codex prefers user-message events and uses visible
  user messages between requests when those events are absent. Requests
  without prompt records stay visible in order.
- The chart shows input per recorded request, including cache, with a
  marker for an observed compaction between samples. It follows the
  selection in long sessions.
- Context opens on the largest comparable positive change when one exists.
  It skips known model, compaction and native request-source boundaries.
  The peak is the largest recorded input across the
  session. Each has a direct jump.
- A compaction comparison uses recorded requests from the immediately
  adjacent segments. The change is a difference between requests, which
  can also include a model or prompt change. Unknown category counts stay
  unavailable. A tool result estimate measures visible text.
- Prompt previews and tool labels are constructed in memory from the local
  journal. Context uses the existing index and persists no new raw content.
- Actions shows results linked by journal order and calls issued by the
  selected request. The call's result status can be linked, recorded without
  a link, or unobserved. Recognized attachments carry the observed media type
  and tool label. Attachment payloads have no text-token estimate.
- Request evidence explains a selected pair inside one model and compaction
  segment. For Claude Code it joins exact request references to saved
  snapshots, compares message identities and estimates visible changes.
  It counts added and removed attachments and thinking blocks independently
  of the token estimates. The request total is a provider counter.
  For Codex it estimates typed input entries between the two usage samples.
  Exact membership of those Codex entries in the selected request is
  unavailable. Unknown snapshots, missing message records and opaque blocks
  remain visible as gaps. The existing Actions view remains available.

## Startup context

Use [VPM-53](https://linear.app/posaas-labs/issue/VPM-53/stage-1-record-a-startup-context-baseline-per-client-and-harness)
for scope and verification. A baseline is one observed startup of a specific
client and model. Its reported input includes cache reads and cache creation
where the provider reports those separately.

- A Claude startup capture requires confirmed native subscription sign-in.
  Claude Code supplies a native category report before the control message.
  It supplies the reported input in the response to that message. Its source
  list can name instruction files, skills and MCP entries.
- Codex category counts estimate visible journal blocks using o200k. Lens
  separates the recorded instruction envelope, recognized skill catalog,
  tool schemas and opening messages. Its first usage sample supplies the
  reported total. The journal can omit built-in tools and system context.
- The difference is signed, and includes missing data and estimation error.
  Deferred categories describe availability and are excluded from the total.
  The estimate is shown as a percentage of the corresponding reported input.
  When it exceeds the reported input, the summary keeps the ratio and labels
  the overestimate.
- Comparisons require verified plain `hi` controls and identical recorded
  client, model, client version, workspace, launch settings, effort and window.
  Codex launch identity includes the recorded sandbox and permission
  settings. The index keeps a fingerprint of those fields. Legacy baselines
  remain browsable and may have incomplete launch evidence.
  A category delta requires observations in both controls. An observed zero
  counts as a measurement.
- Cold-start evidence comes from the beginning of the Codex journal through
  the first usage record. A fork, compaction, or evidence of earlier turns
  limits the label to the first recorded input. Available journal categories
  estimate the visible blocks. A cold-start session links to a verified
  baseline when its recorded setup, harness and kernel agree. Historical
  Claude journals show the first recorded input with setup unverified.
- The index stores the normalized numbers and source metadata. The Claude
  control session runs without native session persistence.

## Agent tools

`lens mcp` gives an AI coding agent the dashboard's views as typed,
read-only MCP tools on stdio, so the agent does not parse terminal output
or the SQLite index. It serves the operator's own agent on the same machine.

- The tools reuse the dashboard's derivations, so a figure matches the
  dashboard for the same period and session. Each result is a bounded
  projection. Lists have a top-N limit and report their totals. Labels are
  clipped. One result is at most 64 KiB, so a call cannot flood the
  agent's context window with a session dump.
- Message search sends prompt previews and the first 480 characters of
  assistant replies to the calling agent. The agent's model provider then
  receives them. This is the only path by which Lens passes assistant
  text on. The index still stores no text. The previews exist in memory
  while a search runs, and the dashboard JSON never includes reply
  previews. A message that no request's context lists is still
  searchable: a session's latest answer, or a Codex opening prompt that is
  counted inside the startup estimate.
- Search scans the most recently active sessions, at most 50, because each
  session costs a journal scan.
- Recorded text is untrusted historical data. The server instructions and
  every text-bearing result say so.

## Code map

- src/journal.rs reads and normalizes the client records.
- src/index.rs maintains the derived local index.
- src/detail.rs associates and estimates visible tool results.
- src/startup owns startup measurements, source attribution and comparison.
- src/review.rs projects dated evidence for the harness supervisor.
- src/main.rs owns the terminal entry point and session list.
- src/titles.rs reads client titles and derives display previews in memory.
- src/messages.rs estimates per-message context for the dashboard in memory.
- src/overview.rs derives the period overview figures from the index.
- src/facts.rs reads whole journals on background threads for the figures
  Home stores.
- src/home.rs adds up the requests of a period in 15-minute slots.
- src/call.rs reads the text of one opened call; src/mask.rs hides key-like
  values in it.
- src/subagents.rs reads the logs of a session's subagents and adds them to
  Home and the session view.
- src/story.rs derives one session as iterations, calls and context by
  destination, in memory.
- src/web.rs serves the loopback dashboard and its JSON API; its pages and
  components come from design/dashboard.
- src/mcp.rs serves `lens mcp`: stdio JSON-RPC and bounded projections of
  the dashboard views for agents.
- src/tui.rs handles navigation and the layout. Modules under src/tui own the
  session grid, the sectioned reader and the context history.
