# Lens dashboard

The local web dashboard served by `lens watch` (loopback only). Two linked
pages replace reading context growth in the terminal:

1. **Sessions** — every indexed Claude Code and Codex session in a period,
   with headline figures and a sortable table. A row opens the session.
2. **Session** — one journal as iterations: a stepped input chart with
   iteration bands and explicit compaction resets, a `/context`-style panel
   for the selected request, and the iteration tree (iteration → request →
   ordered tool calls with result sizes and receiving requests).

The frames load `fixture.js`, a deterministic synthetic payload shaped exactly
like the API, before `lens.js`. The served pages load `lens.js` only and read
`/api/sessions` and `/api/session`. No real prompts, paths or tool output are
stored here.

## Frames

| Frame | State |
| --- | --- |
| sessions | Light theme, last 7 days, sorted by recent activity |
| sessions-dark | The same in the dark theme |
| session | Light theme, the largest session with its peak request selected |
| session-dark | The same in the dark theme |

Every frame is interactive. On Sessions: search, period, client and sort
controls; hover the scatter; click a project to filter; click a row or point
to open the session. On Session: hover or click the chart, click a request in the tree or use ← and →
to select a request; switch Input and Composition (Claude only); expand
iterations, requests and panel categories; use the theme toggle.
Query parameters: `?theme=light|dark`, `?id=<session>`, `?period=24h|7d|30d|all`
and, on the board, `?state=empty`.

## Data mapping

| Shown | Lens source |
| --- | --- |
| Peak input, change, requests, compactions, cache share, input processed | Provider usage samples in the index |
| Growth sparkline | Recorded input per request, downsampled to 48 bucket maxima |
| Iterations | Requests grouped from one recorded prompt to the next |
| Tool calls | Calls issued by a request, in journal order, with the estimated size of the linked result and the receiving request |
| Context panel | Startup groups (Codex estimate, or the newest same-model Claude baseline as a reference) plus per-message estimates since the last compaction; the rest of the reported input is unattributed |
| Window | Codex `model_context_window` per request; for Claude, the baseline's window as a reference |
| Prompts and turns | Recorded prompt previews, held in memory |
| Active span | First to last journal activity |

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
