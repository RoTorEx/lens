# Lens dashboard

The local web dashboard served by `lens watch` (loopback only). Two linked
pages replace reading context growth in the terminal:

1. **Sessions** — every indexed Claude Code and Codex session in a period,
   with headline figures, a peak-input scatter, the projects with the most
   sessions and a sortable table. A row or a chart point opens the session.
2. **Session** — one journal explained: headline figures, input per request,
   the composition of the selected request as a donut, and the whole session
   as a call tree (session → turn → request → what it added) sized by tokens.

The frames load `fixture.js`, a deterministic synthetic payload shaped exactly
like the API, before `lens.js`. The served pages load `lens.js` only and read
`/api/sessions` and `/api/session`. No real prompts, paths or tool output are
stored here.

## Frames

| Frame | State |
| --- | --- |
| sessions | Light theme, last 7 days, sorted by recent activity |
| sessions-dark | The same in the dark theme |
| session | Light theme, the largest session with the peak request selected |
| session-dark | The same in the dark theme |
| session-v2 | Proposal: iterations as bands on a stepped input chart with explicit compaction resets, a /context-style panel for the selected request and the iteration tree (iteration → request → ordered tool calls) |
| session-v2-dark | The same in the dark theme, Composition mode |

Every frame is interactive. On Sessions: search, period, client and sort
controls; hover the scatter; click a project to filter; click a row or point
to open the session. On Session: hover or click the growth chart to select a
request, hover the donut, hover and click the call tree to zoom (breadcrumb or
Esc to go up), switch the tree to **By tool**, and use the theme toggle.
Query parameters: `?theme=light|dark`, `?id=<session>`, `?period=24h|7d|30d|all`
and, on the board, `?state=empty`.

## Data mapping

| Shown | Lens source |
| --- | --- |
| Peak input, change, requests, compactions, cache share, input processed | Provider usage samples in the index |
| Growth sparkline | Recorded input per request, downsampled to 48 bucket maxima |
| Start of segment | Input of the first request, or of the first request after a compaction; Codex startup categories in the tree when estimated |
| Tool results, attachments | Visible-text estimates of linked results (`~`) |
| Assistant output | Reported output of earlier requests in the segment |
| Unattributed | Reported input minus the parts above (donut, tree); per request, the reported rise minus linked estimates |
| Prompts and turns | Recorded prompt previews, held in memory |
| Active span | First to last journal activity |
