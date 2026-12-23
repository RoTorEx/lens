# Lens dashboard

The local web dashboard served by `lens watch` (loopback only). Three linked
pages in one browser tab replace reading context growth in the terminal:

0. **Overview** — the period at a glance: session state, requests, median
   and mean input and output per session, cold start, active time and
   compactions; activity per day by client; a recommended session length;
   the typical input by request number; distributions of length, duration,
   peak and compactions; the cold start over time with Harness launch
   markers; by-version and by-client tables and the heaviest sessions.
1. **Sessions** — a searchable session queue directly under the filters
   and a one-line period summary. A row opens the session.
2. **Session** — one journal with three views:
   - **Context**: a stepped input chart with iteration bands and labelled
     boundaries beside the **selected change** (signed reported change,
     signed category estimates, a separate signed residual, and the
     largest linked call), then **tool evidence** for the selected request
     (calls that reached it and calls it issued, with separate argument and
     result estimates and links to both requests), then the newest-first
     iteration tree beside the request composition panel.
   - **Summary**: session figures, the input chart with compactions, the
     before and after input of each compaction, a per-iteration chart with
     a selectable measure and the iteration table, tools, repeated targets
     and shell programs, request pacing, skills and rule-file reads.
   - **Timing**: source coverage, journal span, launch wall time,
     permission wait and host response, an observed timeline by source,
     the longest intervals, hooks and checks, and a chronological event list.

## Home and the session view

`/` is one page with two levels: every session, then one session. It answers
"which sessions burn tokens, and on what". `dash.js` holds the shared marks
and the session view, `home.js` the table, the charts and the router,
`dash.css` the styles. The earlier pages keep their URLs.

- **Home**: five charts, then the table, on one scrolling page. A switch in
  the fixed bar jumps between the charts and the table. Data: `/api/home`,
  15-minute slots that the page adds up, so every total has one source. A
  chart ignores its own filter; every filter is a chip that removes itself.
  A chart appears only when its data exists. Iterations, calls and failures
  need whole logs: the page asks `/api/facts` until nothing is pending, shows
  "Read 40 of 73 logs" meanwhile, then reads `/api/home` once more.
- **Iteration**: one prompt and every request until the next. A finished
  background task also starts one. Prompts that no request answered join the
  next answered one.
- **Timeline**: iterations follow each other in proportion to their length.
  A pause above 15 minutes takes one fixed place, whatever its length. A
  compaction is a line with both sizes. Data: `/api/story`.
- **Context**: each request's input split into instructions, results by
  destination, messages and the unexplained rest. The parts always add up to
  the reported input: estimates carry `~`, and an overshoot scales them down.
- **Calls**: every call of the iteration in order, compactions between them.
  An open call takes the right half, and its request is marked on the
  timeline. Data: `/api/call`, asked for once per opened call and dropped on
  close. What a log does not record is named, never shown as zero.
- **Tree**: only what the log records. Calls of one request share a frame, an
  arrow leads to the next request, a compaction cuts the flow. Without a link
  between a call and its request there are no frames and no arrows, and the
  view says why.
- **Subagents**: a branch under the call that started one, with its own
  requests and calls; it can be closed. One without a recorded link stands at
  the end of its iteration and says so. Every total includes them.
- **States**: loading, no usage counters, journal unavailable, one iteration,
  more iterations than fit (a strip scrolls, or all fit at once), no failure
  flags in the log (shown as a dash, not as zero).
- **Acceptance**: the inputs of a story add up to the session total in the
  table; Back returns to the same row; every control works from the keyboard;
  nothing is cut at 1440 and 1100 px in both themes.

`dash-fixture.js` is the board's invented data in the same API shape.

## Earlier pages

The frames load `fixture.js`, a deterministic synthetic payload shaped exactly
like the API, before `lens.js`. The served pages load `lens.js` only and read
`/api/sessions`, `/api/session`, `/api/context` and `/api/timing`. No real
prompts, paths or tool output are stored here. The served pages also read
`/api/overview`. The beta-* frames remain the
reviewed proposal; the frames below run the production renderer.

## Frames

| Frame | State |
| --- | --- |
| home, home-dark | Home with the sessions of an invented studio |
| iterations, iterations-dark | One session: timeline, iteration line and table |
| iteration, iteration-dark | One iteration with its calls |
| call, call-dark | One open call with a hidden value and an error |
| context, context-dark | What filled the context of one iteration |
| tree, tree-dark | The calls of one iteration as a tree |
| tree-all, tree-all-dark | Every iteration as one line of the tree |
| iterations-many, iterations-many-dark | Forty iterations with the scrolling strip |
| sessions | Light theme, last 7 days, newest last request first, automated reviews hidden |
| sessions-dark | The same in the dark theme |
| session | Light theme, session `a3f9c1` opened on its largest rise |
| session-dark | The same in the dark theme |
| session-timing | Light theme, recorded session `c41d8e` with partial timing sources |
| session-timing-dark | The same in the dark theme |
| overview | Light theme, last 7 days, automated reviews hidden, synthetic Harness launches |
| overview-dark | The same in the dark theme |
| session-summary | Light theme, session `a3f9c1` in the Summary view |
| session-summary-dark | The same in the dark theme |

Query parameters. Sessions: `q`, `period=24h|7d|30d|all`,
`client=claude|codex|qwen|kimi`, `sort=name|last|peak|requests|compactions`,
`dir=asc|desc`, `automated=all`, and the return target `focus=<id>` with
`y=<scroll>`. Session: `id`, `request=<key>` (stable request link), `n`
(ordinal, current revision only), `view=summary|timing`. Overview takes
`period`, `client` and `automated=all`, shared with Sessions through the
tab's session storage. All take `theme`. On the
board, Sessions takes `state=empty` and Session takes
`fixture=append|rewrite|fail-once|missing` to exercise Refresh: append a
request, rewrite every key, fail the first Refresh, or an unknown session.

## Interaction

- Sessions: `/` focuses search. Sort headers are buttons. The session name
  is the link and the whole row is a click target. Show all and Hide
  automated toggle approval reviews; the hidden count stays visible.
  Opening a row records it, and the breadcrumb or brand returns to the same
  filters, sort, scroll position and focused row.
- Context: choose a request with the chart (click), the request picker,
  ‹ and ›, ← and → anywhere outside a field, Home and End in the chart,
  a row in the tree, or any `#n` link. Links in the change card and
  evidence move focus to the change heading; tree links keep focus in the
  tree. The selected key is kept in the URL; Refresh reopens it by key.
- The tree scrolls inside its card and follows the selection; the
  composition panel stays in view beside it at 1440px.
- Overview: the top navigation switches between Overview and Sessions and
  keeps the period, client and automation choice. Activity switches between
  requests, sessions started and input; duration between active and wall
  clock time. A cold-start point or a heaviest-session row opens the
  session. Every chart has a tooltip; distributions are labelled rows.
- Summary: a request on the chart, an iteration bar or row, a compaction
  or a repeated-call link opens that request in Context with focus on the
  change. The iteration measure is kept while the session stays open.
- Timing: the source filter narrows the event list; clicking a timeline
  mark or a summary row highlights its event. A `Request #n` event opens
  that request in Context when Timing and Session share a revision.

## States

| State | Behaviour |
| --- | --- |
| Linked request missing | Notice, then the largest rise (or the peak) |
| `session-changed` (409) on context | Reread the session once and reopen the same key |
| `request-unavailable` (404) | Inline message in the change and evidence cards |
| `session-unavailable`, `journal-unavailable` (404), `session-ambiguous` (409), `session-id-required` (400) | Explanation and Back to Sessions |
| Refresh fails | Error notice and status; the last successful view stays |
| No usage samples | Header and an explicit empty Context |
| Boundary | Leads with the named boundary and the separate before and after reported inputs; no signed difference, no category comparison, reason shown |
| First request | Leads with “First request” and its reported input |
| Mixed membership | Comparable, so the signed reported change leads; category changes unavailable |
| Residual unknown on one side | Residual row says so |
| Residual exactly zero | No filled bar segment; tiny nonzero values keep a visible sliver |
| Unconfirmed result | “Receipt unconfirmed”, no receiving link |
| Qwen background task notification | Show the estimated output and the originating requests that the journal identifies. Show an unavailable origin if the notification does not identify a call. |
| Attachment with no size | Show the net count of unsized attachments below the estimated changes, separate from the token balance. |
| Tool evidence unavailable | Status and evidence card say so; input is unaffected |
| Overview without sessions | Explicit empty state; widen the period or change the client |
| Fewer than five first compactions | Recommendation says so with the count; curve facts stay |
| Fewer than ten sessions at request 2 | Curve card explains the gap |
| No recorded Harness label | By-version table explains how labels are recorded |
| Summary without compaction | Compactions card states the peak and window share |
| Timing source absent | Lane labelled Not recorded, Not received, Not observed or Unreadable; values Unavailable; no inferred coverage |
| Timing revision differs | Note; request events are not linked |

## Data mapping

| Shown | Lens source |
| --- | --- |
| Peak input, change, requests, compactions, cache share, input processed | Provider usage samples in the index |
| Growth sparkline | Recorded input per request, downsampled to 48 bucket maxima |
| Iterations | Requests grouped from one recorded prompt to the next |
| Tool calls | Calls issued by a request, in journal order, with the estimated size of the linked result and the receiving request |
| Context panel | The same categories for all four clients. Qwen and Kimi estimate the recorded blocks in journal order. Startup groups come from Codex or Claude evidence when available. The rest of the reported input is unattributed. |
| Window | Codex `model_context_window` and Qwen `contextWindowSize` per request. For Claude, a matching baseline window can serve as a reference. Kimi leaves capacity unavailable. |
| Prompts and turns | Recorded prompt previews, held in memory |
| Active span | First to last journal activity |
| Active time | Sum of pauses between dated requests up to the 15-minute idle gap |
| Cold start | First recorded input of a session |
| Recommended length | Lower quartile of requests and active time before the first compaction, at least five sessions |
| Typical input curve | Quartiles of reported input at request numbers reached by at least ten sessions |
| Harness version | Label of a recorded launch linked to the session |
| Repeated target | Second call of one tool on the same named file or target; shell programs grouped separately |

## Beta review proposal

The daily path is **Sessions → Context → request evidence**, with **Timing**
as a sibling view. Use the existing board and synthetic data to review the
proposal before changing the served dashboard.

| Operator question | View | Data |
| --- | --- | --- |
| Which of my sessions should I open? | Search and sort the session queue. The list starts directly after the filters and a compact period summary. Show recording status beside the session and disclose hidden automated reviews. | Session identity, client, model, last request, peak, automation and recording status. The summary uses the displayed sessions' period request counts and cache-eligible input. |
| When did the context grow? | Select a request on the stepped input chart, by arrow key, or from its iteration. Mark compactions and model changes with labelled boundaries. | Reported input per request and the observed boundary. Break the line across a boundary or a missing sample. |
| What caused that change? | Show before and after counts, a signed breakdown, and linked incoming tool evidence. Keep full request composition and the newest-first iteration tree one action away. | `change.reportedDelta`, category estimates and the signed residual. Use argument and result estimates separately, their receiving request, and the recorded membership source. |
| Where was time spent? | Open Timing in the same session. Show observed events by source on one elapsed-time scale with a chronological list beneath. Keep launch duration and journal span separate. | Timing sources, available run and wait measurements, native approvals, and event intervals or points. A host response may be automated. |

Use an explicit empty list and journal-only state. A first request, a
compaction or a model switch has no category comparison. Mixed sources can
have a reported change with no category comparison. A negative residual
stays signed. An unconfirmed tool result has no receiving link. Missing
timing remains unavailable. Display which sources supplied events and leave
gaps blank, with no percentage of active time inferred from gaps.

At 1440×900 and 1024×768 in both themes, the first session row ends above
400px, there is no page-level horizontal scroll, and the active request
and its change are legible together. A keyboard can sort the list, choose a
request, open its evidence and return to the filtered list. Request links
carry the stable key. The board demonstrates the flow with synthetic
data. The product pass verifies stale revisions, refresh recovery, and the
same interactions against local journals.
