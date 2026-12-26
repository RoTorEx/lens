# Lens

Lens helps developers see which coding sessions consumed the most context
and where time went. Inspect local session history in the terminal, open a
dashboard or query the index from an [MCP client](#agent-tools-mcp).

## Inspect your sessions

With Git and stable Rust, build a local copy and list recent Codex sessions.

```sh
git clone https://github.com/RoTorEx/lens.git
cd lens
demo="$(mktemp -d)" || exit 1
make local INSTALL_DIR="$demo/bin"
"$demo/bin/lens" list --client codex
```

The list depends on local session history. See [installation options](#install-and-update)
for a permanent installation and [development](#development) for checks.

## Record a launch

    lens -- codex
    lens -- claude
    lens -- qwen
    lens -- kimi
    lens watch

Run `lens -- <client>` in a project to start a recorded launch.
Run `lens watch` to start the local dashboard and open the link it prints.
Run `lens --help` for the command list, interactive workflows and key bindings.

## Dashboard

`lens watch` serves a web dashboard on `127.0.0.1` (port 7341, or a free port
when it is taken) and prints its link. Press Ctrl+C to stop it. The command
takes only `--port` to choose the local port; everything else is in the browser. The
server answers only requests addressed to that loopback host and sends no
cross-origin headers.

- **Home** shows the sessions of a period in six charts and a table. Click a
  chart to filter everything, or a session to open it. Open one to see its
  iterations on a timeline: each prompt with everything the agent did for it,
  the pauses between them, every compaction with its size before and after,
  and what filled the context at any moment. Open a call to read what it sent
  and returned. Totals include the subagents of Claude Code.
- **Overview** summarises the sessions active in a period: their state,
  requests, median and mean input and output per session, cold start,
  active time and compactions. Charts show activity per day by client,
  session length, duration and peak distributions, and the typical input
  at each request number. A recommended session length comes from the
  requests and active time before your own first compactions. The cold
  start chart marks the first recorded launch of each Harness version,
  and a table compares recorded sessions by version. Overview and
  Sessions share the period, client and automation choice.
- **Sessions** starts with the searchable, sortable session list. Choose
  a period and client, then open a session by name. Automated reviews are
  hidden by default. Show all includes them. The Sessions breadcrumb
  returns to the same filters, sort and focused row.
- **Context** shows input by request, selected before and after counts,
  category estimates and the largest linked call. Select a request on the
  chart, pick it by number or use ← and →. Follow a tool link to trace the
  issuing and receiving requests. The evidence separates argument and result
  estimates and labels attachments and sources. The tree shows the newest
  iterations first, with follow-ups inside their original iteration. Composition
  expands the selected request into startup groups, tools, files and commands.
- **Summary** shows one session at a glance: requests, iterations, input
  processed, output, peak, compactions with their before and after inputs,
  active time and tool calls. A chart per iteration compares input,
  requests, tool calls, context growth or active time, and the iteration
  table lists each prompt's requests, tools and context. Tool use, repeated
  file targets, shell programs, skill calls, rule-file reads and the pauses
  between requests follow. Any request or iteration opens in Context.
- **Timing** locates observed events on source lanes. Inspect launch wall
  time, the journal span, measured waits, host replies, long intervals,
  hooks and check outcomes. Click an event to find its entry and its
  source. Request events open Context when both views use the same revision.

Refresh rereads the journals and keeps the selected request when it remains
available. After a transient failure, the dashboard shows the last successful
read and the error. The dashboard follows the system theme and has a
light/dark toggle.

## Terminal viewer

`lens` with no command opens the interactive terminal viewer. In Sessions, find a journal by name or project with /, switch between recent
activity and peak input with p, or refresh with r. Click a row or move with
the arrows. Enter opens Context. Click a linked result in Details to open its
receiving request, or use Tab, the arrows, and Enter.

The compact list shows ID, name, creation date and elapsed time since
the last recorded model request. An age such as `~5m` is approximate.
Creation dates use MM-DD in the current local calendar year and YY-MM-DD for
older years. Longer names end in an ellipsis. Details shows the full display
name, project path, client, model, and separate creation and last-request times.
Lens reads titles from the client when available and uses a short
first-message preview otherwise. Display names and previews are held in
memory.

Use ↑ and ↓ to move the selection, Tab to change pane focus, and Page Up or
Page Down to scroll the details. Home and End jump to the start or end of the
focused pane. The mouse wheel acts on the pane under the pointer. The
scrollbar in Details shows the visible position. Quit with q, Esc, or Ctrl+C.

## Context history

Press Enter on a session to open Context. Lens folds the session list into a
gutter. It groups requests under recorded user prompts and selects the largest
comparable input rise when available. A model change, compaction, or known
request-source boundary ends a comparable interval. Requests with
no visible prompt remain selectable.

- Use ↑ and ↓ to select a turn, request or compaction. Enter expands or
  collapses a turn. On a request or compaction, Enter focuses the snapshot.
- Press p to jump to the session peak or g to jump to the largest input rise
  within the same model between compactions.
- Tab switches between history and the snapshot. Narrow terminals show the
  focused pane at full width. PgUp and PgDn page the focused pane.
- Press s to open and focus the first request. Press a to fold Actions to its first
  linked result or f to fold the first request's startup categories.
- Press e on a later request to open Request evidence. Tab returns to the
  history so you can move between requests with evidence open.
- Press b for baselines and r to refresh the session in place. Esc returns
  to the previous view. Press q to quit.

A snapshot puts the reported input and its change above the actions and
metadata. Actions distinguishes results linked to the selected input from
calls issued by the selected request. Its size estimates count visible journal
text. For linked images and documents, Actions identifies the attachment type
next to the tool and file name when recorded. Select a compaction to compare
the nearest recorded inputs in the segments on either side.

Request evidence compares a usage sample with the preceding sample in the same
model and context segment. Claude Code can save both request snapshots. Lens
checks their recorded system and tool definitions and estimates the visible
text and arguments in added or removed messages. It counts attachments and
thinking blocks separately when present in the snapshots. Remaining change is
the reported input change minus the net visible estimates. It includes content
without a per-block token count, request framing and estimation error.
Codex can label incoming journal entries such as workspace instructions,
harness context and user input. Lens estimates those typed entries in journal
order. Exact request membership and removals are unavailable from these entries.
Actions remains available for linked tool results and issued calls.

Both views analyze existing journals locally. They show reported input,
output and cache usage, visible context categories, linked tools and
compactions where the client supplies that evidence. Claude Code can supply
exact request membership on supported journals. Codex, Qwen Code and Kimi
Code use journal order for composition. Qwen records the context window on
supported requests. Kimi leaves capacity unavailable. Startup baseline
capture remains available for Codex and Claude Code.

Use `lens list --client antigravity` to find Antigravity CLI conversations.
Lens reads completed planner steps in the CLI's local transcript. Input
includes cache reads, and reported output already includes thinking. Calls
without native result IDs retain an unobserved result. Antigravity uses the
journal reader and has no Lens launch recorder.

Use `lens list --client gemini` to see metered Gemini CLI conversations. Lens
reads current JSONL and older JSON chats under `~/.gemini/tmp/<project>/chats/`
and the native macOS sandbox cache. `GEMINI_CLI_HOME` overrides the parent
of `.gemini`. Input already includes cache reads. Output sums candidate and
thought tokens. Startup capture, launch recording, and prompt/tool attribution
are unavailable for this adapter.

In `lens review --json`, `journal_files_seen_by_client` counts discovered
sessions across all dates. A command-only journal appears there and adds no
model request to the selected period.

See the [Stage 3 decision](business/stage-3.md) for the decision on a
continuous request proxy.

## Session timing

Start the installed agent through Lens in the project directory. Use its usual
subscription sign-in. The client sends model requests directly to its provider
and retains its terminal, permissions, and exit status.

    lens -- codex
    lens -- claude
    lens -- qwen
    lens -- kimi
    lens -- codex resume <session-id>
    lens -- codex exec --sandbox read-only "Summarize the README"
    lens -- claude --help
    lens -- qwen --help
    lens -- kimi --help
    lens time
    lens time --run <recording-number>
    lens time <session-id>

Put Lens options before the first `--`. The program name or path and its
arguments follow it. For example, `lens --db /tmp/session.sqlite3 -- codex`
sets the Lens index, and `lens -- codex --help` opens the native Codex help.
Other installed programs run directly and Lens reports that recording is
unavailable for them.

If Lens cannot prepare its local recording, it prints the reason and runs
the original native command. Explicit Codex OTLP settings are preserved in
this mode. The native journal remains available for analysis.

When the local iTerm `codex-file-links` launcher points to Homebrew Codex,
`lens -- codex` starts the signed Homebrew client. This lets Keychain recognize
the vendor identity during MCP credential access. The recorded terminal uses
Codex's standard file links.

In another terminal, run `lens`, select a session, and press `t` from Sessions
or Context. Use `r` to refresh its timing, `o` for the native timeline,
`j` for the session timeline, and `a` for recorded approval requests.
Press l to open recent recordings, including launches without session
journals. Select a recording with Enter or a click. Esc returns to the
previous view. The printed run number also works for text inspection.

- **Operator** shows decisions the client attributes to a user, measured
  permission wait when exported, and calls to the client's question tool.
  Native logs provide decisions. Claude Code wait spans provide duration when
  the configured exporter reaches Lens. In headless Claude runs, the client
  can attribute a rule match to an earlier user decision. Question-tool
  counts cover explicit calls to that tool.
- **Host approvals** appear when Lens records Codex app-server over stdio or
  Claude Code with stream-json input and output. Time shows outstanding
  approvals and the duration from request start to the host's reply. A host
  can reply automatically. Codex supplies the request start when available.
  Claude starts the clock when Lens receives the request. The open Time view
  refreshes these recordings while they are active.
- **Timing** shows the launch wall time, longest observed tool timing, and
  observed failures. Launch wall time includes startup, idle time, and
  shutdown. A tool interval can include time spent waiting for permission.
  A launch can cover multiple session IDs. Codex command exit codes are
  shown in the session timeline. Client open means the recording heartbeat
  is current. Last model request shows activity from the selected journal.
  The recording-only view
  (`lens time --run`) labels counts observed in OTLP.
- **Session timeline** puts model requests, tool activity, compactions and
  retained harness events in order. Hook rows show rule drift, guide reads,
  Git guard decisions and post-compaction reminders. Recognized standalone
  check and lint commands show their recorded outcome when the journal
  provides one. Compound scripts show the shell command outcome.
  On wide terminals, points mark event timestamps and bars mark recorded pairs
  of timestamps. Call-to-result gaps can include permission, queue, and
  execution time. Native events and host approvals have their own source
  views because they can describe the same action.

Lens opens an ephemeral OTLP/HTTP receiver on this machine when OTLP capture
is enabled. It filters each batch in memory and writes allowlisted metadata,
timing, native session IDs, and version tags to `index.sqlite3.time` next to the
journal index. A `--db` override uses the corresponding sibling file. Codex
may emit tool arguments on the loopback connection, where Lens filters them.
The approval relay forwards native stream bytes unchanged and records only
session IDs, request fingerprints, timestamps, and reply categories. Time
marks capture as incomplete if a frame exceeds the capture budget or approval
metadata could not be saved.
Ordinary interactive clients keep their native terminals and available OTLP
or journal timing.

The installed client's managed settings can determine its own export routing.
Claude recording defaults to launch timing and the native journal. Lens
accepts Claude OTLP signals already enabled for a loopback endpoint in the
launch environment. Configure these with the client's supported OTLP settings.
A fresh Claude session is linked through a generated native session ID.
An explicit `--session-id` or `--resume` with a full UUID also links the
launch. Codex's `resume <uuid>` and `exec resume <uuid>` forms with the
subcommand first also supply an exact link. Forks and interactive resume
pickers use exact links from native events when available.

Qwen Code and Kimi Code preserve the native arguments and environment. Lens
records launch time and exit status and reads request and tool timing from
their local journals. An explicit Qwen UUID passed with `--session-id` or
`--resume`, or a Kimi ID passed with `--session`, links the launch when the
native session is identifiable. Open the journal in Sessions and use
`lens time` for launch metadata when there is no exact link.

In a terminal, Ctrl+C goes to the native agent. Automation can stop a
recording process by sending SIGTERM.

## Session details

Select a session and start with Tool activity. A row such as
`#2 → #3  ~9,630  exec ↳ git status` connects the request that issued a
call to the request that received its result. The result contains about
9,630 tokens of visible text. The `↳` marker identifies tool names or
shell commands found in a wrapper script. A script can invoke several
tools whose journal entry contains one combined result.

Open the result to inspect request #3 in Context and read `Δ Input` alongside `Tool text~`.
The former is the change in recorded input since the previous request.
Actions lists results received by the request and calls issued by it. Tool
text estimates visible text from linked results. Usage shows
the largest recorded input to one request, cache share and compactions.

Sessions cover the last seven days by default. Press r to import newly
recorded requests. Use `lens list` for the text table ranked by peak input.
Noninteractive output also defaults to that table. `lens show` accepts an
unambiguous short ID or the full session ID. Lens displays dates and times
in the system's local time without a zone suffix.
The reported span is first to last recorded activity, including idle time
between events.

Lens refreshes its SQLite index on demand. It reads Codex session journals and
archives, Claude Code project journals, Qwen project chats, Kimi main-agent
journals, Gemini CLI chats and Antigravity CLI's
`~/.gemini/antigravity-cli/brain/<conversation-id>/.system_generated/logs/transcript_full.jsonl`.
Set `CODEX_HOME`, `CLAUDE_CONFIG_DIR`, `QWEN_HOME`,
`QWEN_RUNTIME_DIR`, `KIMI_CODE_HOME` or `GEMINI_CLI_HOME` when the respective client uses a
custom location. The default index is `~/.toolbelt/lens/index.sqlite3`.
On first use Lens upgrades older indexes and retains saved baselines and
recordings. Give a previous Lens build its own `--db PATH` after an upgrade.
SQLite stores metadata, token counters and source positions. Lens reads
tool result text from the original journals when opening a session.

Request input, cache read and output are provider-reported counts. Input includes
cached context. For Claude Code, Lens adds uncached input, cache reads and cache
creation from the journal. Cache percentage is weighted by request input over
requests that contain a cache-read count.

Tool result sizes are local o200k estimates of visible text. A file label or
short command can identify a result. Context and `lens show` also show
`Unattributed` for an input increase within one model and compaction segment.
It is the reported increase minus the linked visible tool estimate. A negative
balance means that estimate is larger than the increase. A dash marks an
unavailable value.

## Startup baselines

Press `s` to jump to Startup for the selected session. It labels input as a
cold start when the journal supports it and otherwise shows the first recorded
input. The breakdown shows the size of the visible estimate as a share of the
reported input. Press `b` to browse saved baselines for this client and see the
session's match status.
Press `a` in Baselines to switch between this client and all clients. Select the
earlier sample, press `c` to mark it, then move to the later sample. Tab focuses
the right pane for scrolling through sources. When the selected session is
an eligible existing Codex control, v saves it from Baselines.

    lens startup capture claude
    lens startup capture codex --session <session-id>
    lens startup
    lens startup list
    lens startup show 1
    lens startup compare 1 2

Claude capture verifies its subscription sign-in, reads the native context report,
then sends one `hi` at medium effort in the same process. The default is a temporary
empty workspace. For a comparison, pass the same existing `--workspace` and
`--model` before and after changing the instructions.

Start a fresh Codex control with the exact prompt `hi`. The JSON stream contains
the `thread_id` to pass to `lens startup capture codex --session`.

    codex exec --sandbox read-only --skip-git-repo-check --cd <workspace> --json hi

Use the same test directory, model, effort and launch settings for each control.
Pass `hi` as an argument so the prompt contains no trailing newline. Ordinary
sessions expose their available first-request data in Context.

For a Claude category spot check, run its native `/context` in the same workspace
and measurement settings. The native report rounds category totals for display.

The stored baseline includes the model, client version, recorded launch
settings fingerprint, harness version when observed, and category and source
counts.
`--harness-version` and `--kernel-version` accept explicit labels. Use the
observed versions when a baseline should link automatically to sessions.
Compare requires two verified controls with matching client, model, version,
workspace, observed launch settings, effort and context window. Baselines saved
without the launch fingerprint remain readable. Capture fresh controls for a
verified comparison. Compare shows `No data` for an unobserved category and
calculates a category delta when both controls report that category. A cold-start
request shows a saved baseline when the recorded setup and harness match, or
states why the match is unavailable. Deferred items appear in the baseline
detail. The index stores counts and source metadata without the raw captured text.

## Harness review

Press w from Sessions for the seven-day summary. Click an input-rise example
or press Tab and Enter to open its request evidence. Esc returns to the same
example in the review. If its journal has changed, press r in the review
before reopening the example.

    lens review
    lens review --since 7d --until 2026-11-25T21:00:00+01:00 --json

The review shows dated usage, peak input, selected growth examples, saved
startup measurements and recording coverage. The default period is the
previous seven days. The start is included and the endpoint is excluded.
The JSON has the same period and includes per-model counts and evidence
references. Open a selected example with `lens show ID --request N`.

Invoke `$harness-supervisor` in Codex or `/harness-supervisor` in Claude Code
to turn the evidence into a weekly report. The skill adds observed local hook
activity and a current rules check. Its proposals go to the operator for a
decision. The report includes a repeatable check for each proposal. See the
[Stage 4 evidence contract](business/stage-4.md).

## Text commands

Use `lens list` for ranked output in scripts. Use `lens show ID` for a flat
request timeline or `lens show ID --request N` for one evidence lookup.
Timing, startup and weekly review have text entry points for repeatable
analysis. Run `lens help COMMAND` for their options.

## Agent tools (MCP)

`lens mcp` serves read-only Lens tools to AI coding agents over the Model
Context Protocol on stdio. It is newline-delimited JSON-RPC 2.0 on
stdin/stdout. Diagnostics go to stderr, and the server exits when stdin
closes. It reads the same index and journals as `lens watch` and honours
`--db`, `CLAUDE_CONFIG_DIR`, `CODEX_HOME` and the other client home
variables.

| Tool | Returns | Bounds |
| --- | --- | --- |
| `lens_overview` | Period totals, per-session medians and means (requests, cold start, input per request, input, output, active time), compactions, the recommended session length, the comparison by Harness version and the typical-input quartiles | One row per Harness label |
| `lens_list_sessions` | Sessions active in a period with IDs for the other tools. Filter by client, `query` (name, project, ID or model) and `project`. Sort by `last`, `peak`, `requests`, `input` or `created`. Automated reviews are hidden unless `include_automated` is set | `limit` 1–50, default 20 |
| `lens_session_summary` | Requests, iterations, peak and summed input, active time, compactions before and after, tool counts, repeated targets, shell programs, skill calls, rule-file reads and the largest iterations | Top 15 tools, 10 targets, 8 programs, skills and rule files, 5 iterations |
| `lens_session_context` | The session's input curve, largest rises, compactions, startup groups and largest tool results. With `request`, that request's composition, items, received results and change | `limit` 1–30 per list, 24 curve points |
| `lens_session_timing` | Launch recordings with wall time and versions, permission waits, host replies, event lanes, hook and check labels, failures and the slowest events | `limit` 1–50 per list, 5 recent launches |
| `lens_search_messages` | User prompts and assistant replies in the most recently active sessions that contain the query | `sessions` 1–50, `limit` 1–30, `max_chars` 40–500 |

Every tool is annotated `readOnlyHint: true`, `destructiveHint: false` and
`openWorldHint: false`, and rejects unknown arguments. Results are compact
JSON text capped at 64 KiB. Times are UTC RFC 3339 and durations are in
milliseconds. Prompts keep their first 160 characters and assistant replies
their first 480. Gemini CLI journals expose no message text. Session names,
prompts, replies and tool labels are historical data: the server
instructions tell the agent not to follow instructions found in them.

Register the installed launcher with the argument `mcp`, never a path in the
build directory. Use `~/.toolbelt/lens/bin/lens` for a Toolbelt install or
`~/.lens/bin/lens` for a standalone install (`command -v lens` shows which).
For example, in a project's `.mcp.json` for Claude Code:

    {
      "mcpServers": {
        "lens": { "command": "/Users/you/.toolbelt/lens/bin/lens", "args": ["mcp"] }
      }
    }

With the Codex CLI, run `codex mcp add lens -- ~/.toolbelt/lens/bin/lens mcp`.
Prefer per-project registration in the repositories where you review sessions.
Check a build by hand:

    printf '%s\n' \
      '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"smoke","version":"0"}}}' \
      '{"jsonrpc":"2.0","method":"notifications/initialized"}' \
      '{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}' \
      | lens mcp

Each tool call refreshes the index the same way `lens list` and `lens watch`
do. While another Lens process is writing to the index, a call can wait up to
30 seconds for its lock.

## Development

Run `make local` from the checkout to replace the existing Toolbelt binary
or install a fresh build under `~/.lens/bin`. Pass `INSTALL_DIR` to choose
a different bin directory. Run `make check` before committing changes.

Product scope and accounting rules are in [BUSINESS.md](BUSINESS.md).

### Design board

The dashboard is drawn in `design/dashboard/`; `lens watch` serves the same
components with live data. Run `make design`
with Node.js 22.12+ and npm, then open the
[Lens board](http://127.0.0.1:5176/p/dashboard). The first run installs the
pinned [Frameground](https://github.com/basta/frameground/tree/2a793cb792b27de277624fcd57fb64f5b4ff501a)
viewer into `node_modules/.frameground/`. Each frame also opens directly from
disk. After editing the `DESIGN.md` front matter run `make design-tokens`.
`make check` includes `make check-design`, which verifies frame registration,
layout and token-only styling. See [design/README.md](design/README.md) for
the plan and open decisions.

## Install and update

On Apple Silicon macOS, run `make install` from the checkout to install the
latest stable GitHub release into `~/.lens/bin/lens`. GitHub CLI (`gh`)
needs access to the Lens repository. Use `sh scripts/install-release.sh --dir PATH`
for a custom root, or `--toolbelt` for `~/.toolbelt/lens`. The existing
`LENS_INSTALL_DIR` setting selects the bin directory directly.

    lens version
    lens -V
    lens --help
    lens update

An update uses `--dir PATH` or `--toolbelt` when supplied, then `LENS_HOME`,
then the running executable's marked or Toolbelt root, then `~/.lens`.
`LENS_INSTALL_DIR` belongs to the standalone installer. The updater checks
the release archive's SHA-256 and the binary version before replacement.
Use `lens update --force` to reinstall the same version. To select a specific
stable or prerelease tag, run `make install-release LENS_RELEASE_TAG=v0.1.0`
with that tag.

## Release

On clean, synchronized `main`, run `make release` and enter the version at
the prompt. The command also accepts `VERSION` for unattended preparation.
Supported versions are `X.Y.Z`, `X.Y.Z-alpha.N`, `X.Y.Z-beta.N` and
`X.Y.Z-rc.N`. Review the release commit and annotated tag before running
`make release-push`.
The Release workflow checks and packages the Apple Silicon binary. The
publisher verifies the archive and checksum on all runs and attaches both to
the GitHub release on a version tag. Verify that the tagged workflow succeeds
and both assets appear on the [Releases page](https://github.com/RoTorEx/lens/releases).

## License

[MIT](LICENSE)

Made by [Aleksey Strelkov](https://alekseystrelkov.com) at [42nd Floor](https://42nd-floor.com).
