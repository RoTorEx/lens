# Changelog

## [Unreleased]

- Show the compactions of Antigravity CLI sessions, with their time, the input
  before and after, and the summary in the context views. Lens reported none
  before. Sessions that are already in the index are read again once.

## [0.5.0] - 2026-12-23

- Include Claude and Codex sessions when a profile links its journal directory
  directly to the default location.
- Open `lens watch` on a new page. A session is now a line of iterations: one
  prompt and everything the agent did for it. Pauses, named compactions and
  what filled the context sit on the same timeline. Overview and the earlier
  session views stay available from the top bar.
- Show every session of a period on one page: which sessions burn more than
  usual, the running total, the hours, the tokens per session, how fast the
  context fills up, and the table. A click on a chart filters the page.
- Count iterations, calls and failures for every session on that page. The
  first time Lens reads whole logs in the background, then it keeps the
  numbers in its index. No text from a log is stored.
- Show what the tokens went on: shell output, files, instructions, messages
  and so on, for every session at once. Click one to count only that on the
  whole page. The split is an estimate.
- List the calls of an iteration with their time, duration, failure and size,
  and open one to see its input and output. The text is read from the log when
  you open the call, is not stored, and values that look like keys are hidden.
  Hiding is a guess and can miss a key.
- Show an iteration, or the whole session, as a tree: requests in order and
  the calls each one sent. Codex does not log which script ran a command, so
  its tree shows only the order.
- **Totals on Home are now larger.** They include the subagents of Claude Code:
  tokens, requests, calls and failures. A session that used many subagents can
  grow several times. The session tree shows each subagent under the call that
  started it. Overview, Sessions, the terminal viewer and `lens mcp` still
  count the main agent only, and the two older pages say so.
- Show the API price that Claude Code records for a session. It appears only
  when it covers the same tokens as the session; otherwise Lens says why there
  is none. Other agents do not log a price.
- Add `lens watch --port` to choose the local port.

## [0.4.4] - 2026-12-10

- Add `lens mcp`, a read-only MCP server on stdio for AI coding agents. Its
  bounded tools are `lens_overview`, `lens_list_sessions`,
  `lens_session_summary`, `lens_session_context`, `lens_session_timing` and
  `lens_search_messages`, and they reuse the dashboard's views of the index
  and journals.

## [0.4.3] - 2026-12-05

- Use -V for version, -v for diagnostics on stderr, and --help for help.

### Fixed

- Keep release installer settings from redirecting an update away from the active Lens home.
- Publish exactly the reviewed release refs and keep prereleases off the stable channel.

## [0.4.2] - 2026-12-03

- Add an Overview page to `lens watch`: session state, requests, median and
  mean input and output per session, cold start, active time and
  compactions, with activity by day and client, distributions of length,
  duration, peak and compactions, the typical input at each request number
  and a recommended session length from the operator's own compactions.
  Mark recorded Harness launches on the cold-start trend and compare
  recorded sessions by Harness version.
- Add a Summary view to each session: session figures, compactions with
  their before and after input, a chart and table per iteration, tool use,
  repeated targets, shell programs, skill calls, rule-file reads and the
  pacing of requests. Every entry opens its request in Context.
- Label Claude skill calls with the skill name.
- Index Gemini CLI chat journals and report discovered journal counts by client,
  including sessions with no model usage.
- Index native Antigravity CLI conversations, per-step input, cache reads and
  output in the session list, context timeline and dated review.
- Show Claude's individual message inputs when its usage counter sums multiple
  model iterations. Exclude these pairs from comparable context-growth examples.
- Preserve Git-derived Harness labels in timing recordings and expose whether
  the launch enabled telemetry capture in the JSON review.

## [0.4.1] - 2026-11-30

- Explain Qwen background task notifications in Context and link their
  recorded originating calls. Show unsized attachment changes separately
  from the token balance.

- Record native Qwen Code and Kimi Code launches. Compare their provider
  counters, journal-order context categories, tool calls and compactions
  beside Codex and Claude Code in Sessions and Context.
- Migrate local session and timing indexes to accept the new client IDs
  while retaining existing controls and recordings.

## [0.4.0] - 2026-11-29

- Keep the original native command running when recording storage or the
  local telemetry receiver cannot start. Preserve explicit Codex OTLP settings.
- Give the dashboard stable request lookup, comparable context changes,
  separate tool argument and result sizes, and explicit missing evidence.
  Scope overview usage and cache counts to the selected period.
- Distinguish missing journals and unresolved session links from temporary
  dashboard failures, with a separate response for ambiguous short IDs.
- Serve session timing and recording coverage from the same session links
  as the terminal, including host approvals and late telemetry. Keep older
  timing databases readable without a write on access.
- Put the searchable session list first in `lens watch` and restore filters,
  sort and focus on return. Show the count of hidden automated reviews and
  allow them to be included.
- Add an in-session Context view with a stepped input chart, boundaries,
  signed category estimates, and direct links between the issuing and
  receiving requests. Refresh preserves the request key when possible and
  keeps the last successful view after a temporary failure.
- Add a Timing view with source lanes, measured waits, observed checks and
  launch durations separate from the journal span.
- Break down Claude requests from their recorded snapshots, size images and
  hidden thinking, calibrate text estimates to provider counts, and count
  Codex reasoning and post-compaction history. On a real week the median
  unexplained share of peak input fell from 38% to 5%.
- List iterations and requests newest first, and show messages sent while
  the agent was working as follow-ups inside their iteration for both
  clients.

- Identify images and documents in Context and request evidence, with names
  from linked tool results and token estimates limited to visible text.
- Show the last model request and order retained harness events, requests,
  and observed check outcomes together in the session timeline.

## [0.3.3] - 2026-11-28

- Run native commands with `lens -- PROGRAM [ARG]...`. Lens records Codex and
  Claude Code and passes other installed programs through without recording.
- Use the signed Homebrew Codex for recording when the iTerm file-links launcher
  is first on PATH, so Keychain sees the vendor identity.

## [0.3.2] - 2026-11-28

- Launch recorded native sessions with `lens codex` or `lens claude`. Open the
  interactive session dashboard with `lens watch`.

## [0.3.1] - 2026-11-26

- Show interactive workflows, key bindings and text command examples in
  `lens --help`.
- Find and refresh sessions in place, sort by peak input, and open exact
  receiving requests from linked tool results.
- Browse recent recordings and weekly examples in the terminal, including
  recordings that precede their session journal.
- Compare and save existing startup controls in Lens. Report unreadable
  baselines alongside readable ones.
- Keep Context and Time on the same refreshed journal and skip known
  request-source boundaries when choosing a comparable rise.
- Rebuild older journal indexes during an interruptible first load. Refresh
  the weekly review before reopening examples whose journals have changed.
- Add `lens review` and a versioned JSON evidence export for weekly harness
  reviews, including dated requests, scoped cache counters, startup
  measurements and timing coverage.
- Inspect request evidence in Context with e or `lens show ID --request N`.
  Compare Claude Code request snapshots and see typed Codex input entries
  alongside provider counts and journal coverage.
- Show outstanding approval requests, reply timing, and request resolution
  for recorded Codex app-server and Claude Code stream-json sessions.
- Save approval metadata independently of stream forwarding and report
  incomplete capture.
- End launch and outstanding approval intervals when the client exits.
- Show the estimated unattributed part of input growth in Context and
  `lens show`.
- Name the failure count source in recording-only Time and point to the
  Codex session journal for command exit codes.

## [0.3.0] - 2026-11-25

- Record local native OpenTelemetry from subscription agent launches with
  `lens record codex` and `lens record claude`.
- Open Time from Sessions or Context to inspect permission activity, tool
  latency, failures and capture coverage. Show journal timing when local
  native events are unavailable.
- Inspect live and completed recordings with `lens time` and
  `lens time --run`. Keep exact session links and launch provenance.

## [0.1.1] - 2026-11-25

- Inspect startup context in session details and browse and compare saved
  Claude Code and Codex baselines.
- Open Context from a session to browse snapshots by user prompt, inspect
  tool activity and compare recorded input across compactions.
- Verify control prompts and recorded setup before comparing startup baselines.
  Show matching baselines alongside sessions when the setup is known.
- Check Claude subscription sign-in before sending the startup control prompt.
- Jump to the peak or largest rise. Show linked result text and issued calls
  separately, wrap long tool labels, and return from Baselines to the same view.
- Distinguish cold-start input from the first recorded input and show the
  estimated share. Mark missing categories in a comparison and calculate
  category changes only when both controls include a measurement.

## [0.1.0] - 2026-11-24

- Add the Lens session list and request timeline for Claude Code and Codex.
- Show local tool output estimates alongside provider-reported request usage.
- Refresh a local SQLite index incrementally from current and archived journals.
- Install and update the local binary in Toolbelt with `make local`.
- Browse sessions by last request in a two-pane view with session names,
  short IDs, creation dates and relative request ages.
- Read metadata, tool activity, usage and the request timeline in separate
  sections of a scrollable detail pane. Dates and times use the local clock.
- Identify tool calls and Codex script references alongside request usage.
  Link the largest tool results to the requests that issued and received them.
- Keep the session list compact and give wider windows to the request table.
- Publish checked Apple Silicon binaries and SHA-256 files through GitHub
  Releases. Install them into Toolbelt with `make install` or `lens update`.
- Show the installed version with `lens version` or `lens --version`.
